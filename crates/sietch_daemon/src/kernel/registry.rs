//! The registry: the services registered in the daemon and how each is running. It runs nothing
//! and knows no transport. It is the one writer of what it holds: commands come in over a channel,
//! and every change is published as a snapshot that anyone reads without the channel. Each service
//! it registers gets its place in the runtime state, `services/<id>/`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};

use sietch_common::error_chain;
use sietch_state::{Expected, Key, State, StateError};
use tokio::sync::{mpsc, oneshot, watch};

use super::{Lifecycle, ServiceId, ServiceKind, Spec, TransportKind, lifecycle::SERVICES};

/// How many commands wait for the registry before a caller waits too.
const COMMANDS: usize = 64;

/// Turns a spec into the service it names, with whatever the service needs. The daemon gives one
/// to the registry; a closure from a spec to a [`ServiceKind`] is one.
pub trait Build<S>: Send + Sync + 'static {
    /// The service `spec` names.
    fn build(&self, spec: &S) -> ServiceKind<S>;
}

impl<S, F> Build<S> for F
where
    F: Fn(&S) -> ServiceKind<S> + Send + Sync + 'static,
{
    fn build(&self, spec: &S) -> ServiceKind<S> {
        self(spec)
    }
}

/// The registry was stopped, so it can no longer take a command.
#[derive(Debug, thiserror::Error)]
#[error("the registry has stopped")]
pub struct RegistryClosed;

/// The registered services, in the order they were registered.
#[derive(Debug, Clone)]
pub struct RegistrySnapshot<S> {
    entries: Vec<EntryView<S>>,
}

/// One registered service: what it is, who registered it, and how it is running.
#[derive(Debug, Clone)]
pub struct EntryView<S> {
    /// Its id.
    pub id: ServiceId,
    /// What it was registered as.
    pub spec: S,
    /// The service, of its kind.
    pub kind: ServiceKind<S>,
    /// The service that registered it, if one did.
    pub registered_by: Option<ServiceId>,
    /// How it is running, once the supervisor started it.
    pub lifecycle: Option<Lifecycle>,
}

/// What to do to get from the services running to the ones registered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The transports the services to run need.
    pub transports: BTreeSet<TransportKind>,
    /// Running and no longer registered, last started first.
    pub stop: Vec<ServiceId>,
    /// Registered and never started, in the order they were registered.
    pub start: Vec<ServiceId>,
}

impl Plan {
    /// Whether there is nothing to stop or start.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.stop.is_empty() && self.start.is_empty()
    }
}

impl<S: Spec> RegistrySnapshot<S> {
    /// The registered services, in the order they were registered.
    #[must_use]
    pub fn entries(&self) -> &[EntryView<S>] {
        &self.entries
    }

    /// The registered service `id`.
    #[must_use]
    pub fn entry(&self, id: &ServiceId) -> Option<&EntryView<S>> {
        self.entries.iter().find(|entry| &entry.id == id)
    }

    /// The plan from `started` (every service started and not stopped since, done or not, in the
    /// order they were started) to these services. A service that ended stays started: it is not
    /// started again.
    #[must_use]
    pub fn plan(&self, started: &[ServiceId]) -> Plan {
        let registered: BTreeSet<&ServiceId> = self.entries.iter().map(|entry| &entry.id).collect();
        let started_set: BTreeSet<&ServiceId> = started.iter().collect();
        Plan {
            transports: self
                .entries
                .iter()
                .filter_map(|entry| entry.kind.transport())
                .collect(),
            stop: started
                .iter()
                .rev()
                .filter(|id| !registered.contains(id))
                .cloned()
                .collect(),
            start: self
                .entries
                .iter()
                .map(|entry| &entry.id)
                .filter(|id| !started_set.contains(id))
                .cloned()
                .collect(),
        }
    }
}

/// The registry: start it with [`Registry::boot`], then reach it through its [`RegistryHandle`].
#[derive(Debug)]
pub struct Registry;

impl Registry {
    /// Start the registry: the services in the runtime state under `services/` (what this daemon,
    /// or the leader, ran) together with `base`, each spec once, the base first. What was under
    /// `services/` is replaced by what is registered now.
    ///
    /// # Errors
    /// [`StateError`] when the runtime state cannot be read or cleared.
    pub async fn boot<S: Spec>(
        build: impl Build<S>,
        state: State,
        base: Vec<S>,
    ) -> Result<RegistryHandle<S>, StateError> {
        let stored = stored_specs::<S>(&state)?;
        clear(&state).await?;
        let mut desired = base;
        for spec in stored {
            if !desired.contains(&spec) {
                desired.push(spec);
            }
        }
        let (commands, received) = mpsc::channel(COMMANDS);
        let (published, view) = watch::channel(Arc::new(RegistrySnapshot {
            entries: Vec::new(),
        }));
        let mut owner = Owner {
            build: Box::new(build),
            state,
            entries: BTreeMap::new(),
            order: Vec::new(),
            numbers: BTreeMap::new(),
            published,
        };
        for spec in desired {
            owner.register(spec, None).await;
        }
        owner.publish();
        tokio::spawn(owner.serve(received));
        Ok(RegistryHandle {
            commands,
            view,
            by: None,
        })
    }
}

/// The registry, as the daemon, the supervisor and the services reach it. Cheap to clone.
pub struct RegistryHandle<S> {
    commands: mpsc::Sender<Command<S>>,
    view: watch::Receiver<Arc<RegistrySnapshot<S>>>,
    /// The service this handle was given to: what it registers is recorded as registered by it.
    by: Option<ServiceId>,
}

impl<S> Clone for RegistryHandle<S> {
    fn clone(&self) -> Self {
        Self {
            commands: self.commands.clone(),
            view: self.view.clone(),
            by: self.by.clone(),
        }
    }
}

impl<S> fmt::Debug for RegistryHandle<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryHandle")
            .field("by", &self.by)
            .finish_non_exhaustive()
    }
}

impl<S: Spec> RegistryHandle<S> {
    /// Register `spec`: the supervisor starts it with the next plan. It cannot be refused; its id
    /// is the registry's to give.
    ///
    /// # Errors
    /// [`RegistryClosed`] when the registry has stopped.
    pub async fn register(&self, spec: S) -> Result<ServiceId, RegistryClosed> {
        let (reply, id) = oneshot::channel();
        self.send(Command::Register {
            spec,
            by: self.by.clone(),
            reply,
        })
        .await?;
        id.await.map_err(|_| RegistryClosed)
    }

    /// Take `id` out: the supervisor stops it with the next plan. Whether it was registered.
    ///
    /// # Errors
    /// [`RegistryClosed`] when the registry has stopped.
    pub async fn deregister(&self, id: &ServiceId) -> Result<bool, RegistryClosed> {
        let (reply, removed) = oneshot::channel();
        self.send(Command::Deregister {
            id: id.clone(),
            reply,
        })
        .await?;
        removed.await.map_err(|_| RegistryClosed)
    }

    /// Make the registered services `desired`, as the leader runs them: a registered service whose
    /// spec is still desired stays (and keeps running), the others go, and the desired specs not
    /// yet registered are registered.
    ///
    /// # Errors
    /// [`RegistryClosed`] when the registry has stopped.
    pub async fn converge(&self, desired: Vec<S>) -> Result<(), RegistryClosed> {
        let (reply, done) = oneshot::channel();
        self.send(Command::Converge { desired, reply }).await?;
        done.await.map_err(|_| RegistryClosed)
    }

    /// The registered services now.
    #[must_use]
    pub fn snapshot(&self) -> Arc<RegistrySnapshot<S>> {
        Arc::clone(&self.view.borrow())
    }

    /// A receiver that sees every change of the registered services.
    #[must_use]
    pub fn changes(&self) -> watch::Receiver<Arc<RegistrySnapshot<S>>> {
        self.view.clone()
    }

    /// This handle, for the service `id`: what it registers is recorded as registered by it.
    pub(crate) fn for_service(&self, id: &ServiceId) -> Self {
        Self {
            by: Some(id.clone()),
            ..self.clone()
        }
    }

    /// Record how `id` is running. Ignored when `id` is no longer registered.
    pub(crate) async fn lifecycle(&self, id: &ServiceId, lifecycle: Lifecycle) {
        if self
            .send(Command::Lifecycle {
                id: id.clone(),
                lifecycle,
            })
            .await
            .is_err()
        {
            tracing::debug!(%id, "the registry has stopped; a lifecycle change is not recorded");
        }
    }

    async fn send(&self, command: Command<S>) -> Result<(), RegistryClosed> {
        self.commands
            .send(command)
            .await
            .map_err(|_| RegistryClosed)
    }
}

enum Command<S> {
    Register {
        spec: S,
        by: Option<ServiceId>,
        reply: oneshot::Sender<ServiceId>,
    },
    Deregister {
        id: ServiceId,
        reply: oneshot::Sender<bool>,
    },
    Converge {
        desired: Vec<S>,
        reply: oneshot::Sender<()>,
    },
    Lifecycle {
        id: ServiceId,
        lifecycle: Lifecycle,
    },
}

struct Entry<S> {
    spec: S,
    kind: ServiceKind<S>,
    registered_by: Option<ServiceId>,
    lifecycle: Option<Lifecycle>,
}

/// The registry's task: the only one that changes what is registered.
struct Owner<S> {
    build: Box<dyn Build<S>>,
    state: State,
    entries: BTreeMap<ServiceId, Entry<S>>,
    /// The ids in the order they were registered.
    order: Vec<ServiceId>,
    /// The last number given to each name.
    numbers: BTreeMap<&'static str, u64>,
    published: watch::Sender<Arc<RegistrySnapshot<S>>>,
}

impl<S: Spec> Owner<S> {
    async fn serve(mut self, mut commands: mpsc::Receiver<Command<S>>) {
        while let Some(command) = commands.recv().await {
            match command {
                Command::Register { spec, by, reply } => {
                    let id = self.register(spec, by).await;
                    self.publish();
                    // The caller may have stopped waiting; the service is registered all the same.
                    let _ = reply.send(id);
                }
                Command::Deregister { id, reply } => {
                    let removed = self.deregister(&id).await;
                    self.publish();
                    let _ = reply.send(removed);
                }
                Command::Converge { desired, reply } => {
                    self.converge(desired).await;
                    self.publish();
                    let _ = reply.send(());
                }
                Command::Lifecycle { id, lifecycle } => {
                    if self.record(&id, lifecycle).await {
                        self.publish();
                    }
                }
            }
        }
    }

    async fn register(&mut self, spec: S, registered_by: Option<ServiceId>) -> ServiceId {
        let kind = self.build.build(&spec);
        let number = self.numbers.entry(kind.name()).or_insert(0);
        *number += 1;
        let id = ServiceId::new(kind.name(), *number);
        self.keep(&id, "spec", Some(&spec)).await;
        self.entries.insert(
            id.clone(),
            Entry {
                spec,
                kind,
                registered_by,
                lifecycle: None,
            },
        );
        self.order.push(id.clone());
        id
    }

    async fn deregister(&mut self, id: &ServiceId) -> bool {
        if self.entries.remove(id).is_none() {
            return false;
        }
        self.order.retain(|registered| registered != id);
        self.forget(id).await;
        true
    }

    async fn converge(&mut self, desired: Vec<S>) {
        let mut wanted = desired;
        let mut going = Vec::new();
        for id in &self.order {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            match wanted.iter().position(|spec| spec == &entry.spec) {
                Some(at) => {
                    wanted.remove(at);
                }
                None => going.push(id.clone()),
            }
        }
        for id in going {
            self.deregister(&id).await;
        }
        for spec in wanted {
            self.register(spec, None).await;
        }
    }

    /// Record `lifecycle` for `id`; whether anything changed.
    async fn record(&mut self, id: &ServiceId, lifecycle: Lifecycle) -> bool {
        let Some(entry) = self.entries.get_mut(id) else {
            return false;
        };
        if entry.lifecycle.as_ref() == Some(&lifecycle) {
            return false;
        }
        entry.lifecycle = Some(lifecycle.clone());
        self.keep(id, "lifecycle", Some(&lifecycle)).await;
        true
    }

    /// Write `value` at `services/<id>/<part>`, or remove it. The registry goes on when the state
    /// refuses: what is registered is the registry's, and the state only mirrors it.
    async fn keep<T: serde::Serialize + Sync>(
        &self,
        id: &ServiceId,
        part: &str,
        value: Option<&T>,
    ) {
        let kept = match id.key(part) {
            Ok(key) => match value {
                Some(value) => self.state.put(&key, value, Expected::Any).await.map(drop),
                None => self.state.delete(&key, Expected::Any).await.map(drop),
            },
            Err(error) => {
                tracing::error!(%id, part, error = %error_chain(&error), "no state key for a service");
                return;
            }
        };
        if let Err(error) = kept {
            tracing::error!(%id, part, error = %error_chain(&error), "could not record a service in the runtime state");
        }
    }

    /// Remove everything `id` had in the runtime state, its own data with it.
    async fn forget(&self, id: &ServiceId) {
        let prefix = match Key::parse(&format!("{SERVICES}/{id}")) {
            Ok(prefix) => prefix,
            Err(error) => {
                tracing::error!(%id, error = %error_chain(&error), "no state key for a service");
                return;
            }
        };
        let keys: Vec<Key> = self.state.snapshot().keys_under(&prefix).cloned().collect();
        for key in keys {
            if let Err(error) = self.state.delete(&key, Expected::Any).await {
                tracing::error!(%id, %key, error = %error_chain(&error), "could not forget a service's state");
            }
        }
    }

    fn publish(&self) {
        let entries = self
            .order
            .iter()
            .filter_map(|id| {
                self.entries.get(id).map(|entry| EntryView {
                    id: id.clone(),
                    spec: entry.spec.clone(),
                    kind: entry.kind.clone(),
                    registered_by: entry.registered_by.clone(),
                    lifecycle: entry.lifecycle.clone(),
                })
            })
            .collect();
        self.published
            .send_replace(Arc::new(RegistrySnapshot { entries }));
    }
}

/// The specs at `services/<id>/spec` in the runtime state, in key order.
fn stored_specs<S: Spec>(state: &State) -> Result<Vec<S>, StateError> {
    let snapshot = state.snapshot();
    let Ok(prefix) = Key::parse(SERVICES) else {
        return Ok(Vec::new());
    };
    let mut specs = Vec::new();
    for key in snapshot.keys_under(&prefix) {
        // Only the spec itself: a service's own data may hold a path named `spec` too.
        let is_spec = matches!(
            key.as_str().split('/').collect::<Vec<_>>()[..],
            [_, _, "spec"]
        );
        if is_spec && let Some((spec, _)) = snapshot.get::<S>(key)? {
            specs.push(spec);
        }
    }
    Ok(specs)
}

/// Remove everything under `services/`.
async fn clear(state: &State) -> Result<(), StateError> {
    let Ok(prefix) = Key::parse(SERVICES) else {
        return Ok(());
    };
    let keys: Vec<Key> = state.snapshot().keys_under(&prefix).cloned().collect();
    for key in keys {
        state.delete(&key, Expected::Any).await?;
    }
    Ok(())
}
