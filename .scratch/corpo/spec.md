---
título: Corpo, o runtime de Liet, Duncan e Thufir (v1)
label: ready-for-agent
criado: 2026-10-27
fontes: DESENHO.md, GLOSSARY.md, docs/adr/0001–0008
---

# Corpo v1

## Problem Statement

Hoje Liet, Duncan e Thufir vivem dentro do Claude Code. A identidade entra por um plugin (`SessionStart`) e fica presa a cada Mac: `self.md` e `moments.md` locais, que nunca sincronizam. As ferramentas, a memória e o contexto são o que o harness decide. A PoC `in_a_diet` mostrou que outro runtime consegue carregar a identidade, mas é um REPL de um agente só: uma conversa única que cresce sem fim, o preamble congelado, um portão no stdin e nenhum jeito de ser acordado por algo que não seja o Pedro.

Do ponto de vista do Pedro, faltam:
- um lugar próprio, fora de qualquer harness, onde os três agentes existam uma vez só, sem cópia por máquina;
- contexto limpo e barato, sem o viés de brevidade de uma conversa eterna;
- guardrails que ele mesmo gere, mudando a qualquer momento, com tudo o que é sensível passando por ele;
- agentes que trabalhem por objetivo, sejam consultáveis a qualquer hora e acordem com eventos;
- continuidade quando uma máquina cai.

## Solution

O corpo é um daemon próprio, sem dependência do Claude Code, construído sobre a biblioteca `rig`. A cada momento um único daemon é o **principal** e roda todo o runtime: agentes livres, sessões, loop, ferramentas, guardrails, eventos e fila de aprovações. Os outros daemons são **proxies**: dão acesso ao sistema local da sua máquina e ficam em espera quente. Se o principal cair, um proxy assume pelo lease, com mandato novo.

Os agentes são únicos e não ficam presos a máquina. A identidade (self e diário) vive num storage próprio, encriptada pela chave do agente, que vem de um `SecretStorage`. O agente livre atende consultas e eventos, cada um com um contexto novo. Uma sessão existe para um objetivo, carrega um perfil (`agent.md` do catálogo) e termina quando o agente propõe e quem abriu confirma. As ferramentas chegam por uma lista fixa (tools base + meta-tools do catálogo), para não quebrar o cache. Os guardrails são únicos e geridos pelo Pedro, e tudo o que precisa dele vai para uma fila de aprovações que avisa por notificação.

## User Stories

### Daemon e papel
1. As Pedro, I want to start a daemon on any Mac, so that the body runs without Claude Code.
2. As Pedro, I want a daemon started with a single agent (`corpo --as liet`), so that I can run just one agent when that is all I need.
3. As Pedro, I want a daemon able to host all three agents, so that one process serves Liet, Duncan and Thufir.
4. As Pedro, I want every daemon able to become principal by changing role only, so that no machine is special.
5. As Pedro, I want exactly one principal at a time, so that no agent ever runs in two places.
6. As Pedro, I want the principal to renew a lease in the runtime-state storage, so that the others know it is alive.
7. As Pedro, I want a proxy to take the lease when it expires, following a priority order I configure, so that failover is predictable.
8. As Pedro, I want every write from the principal to carry its mandate, so that a stuck former principal cannot corrupt anything.
9. As Pedro, I want a former principal that comes back to become a proxy, so that it rejoins without conflict.
10. As Pedro, I want proxies to keep reading the runtime state continuously, so that any of them can take over at once.
11. As Pedro, I want a failover to restore free agents, open sessions, the approval queue and scheduled events, so that work continues where it stopped.
12. As Pedro, I want the interrupted turn to restart without redoing any interrupted tool, so that no side effect runs twice.
13. As Pedro, I want to see each daemon's role and mandate, so that I know which one is principal.

### API e autenticação
14. As Pedro, I want an HTTP API for clients, so that I can talk to the agents from the CLI, nvim or other tools.
15. As a daemon, I want gRPC between daemons, so that the principal reaches proxies and they can take over.
16. As Pedro, I want streamed answers, so that I see the agent's reply as it is written.
17. As Pedro, I want authentication behind a trait, so that I can pick mTLS, token or airshell later without changing the core.
18. As Pedro, I want unauthenticated calls refused, so that nobody else drives my agents.

### Agente livre
19. As Pedro, I want to query an agent directly, outside any session, so that I can talk to Liet at any time.
20. As Pedro, I want each query to start from a fresh context, so that the free agent's context never grows without bound.
21. As an agent, I want my core identity in every context, so that I am always who I am.
22. As an agent, I want to search my diary and the history on demand, so that I remember without carrying everything.
23. As a free agent, I want access to the history of all sessions of all agents, so that I can find what any of them did.
24. As a free agent, I want to read only my own diary, so that each agent's identity stays its own.
25. As a free agent, I want to open a session with an objective, so that I can turn a request or an event into focused work.

### Sessão
26. As Pedro, I want to open a session with an agent, an objective, a profile and a project, so that the work is scoped from the start.
27. As an event, I want to be able to open a session, so that external triggers become work.
28. As an agent, I want to run several sessions at once, so that I can work on more than one objective.
29. As an agent, I want to propose that the objective is done, so that the session can end.
30. As whoever opened a session, I want to confirm the end, so that nothing closes without the opener agreeing.
31. As a free agent, I want to confirm the end of sessions opened by events, and escalate to Pedro when needed, so that event-driven work has an owner.
32. As a free agent, I want a "session ended" event, so that I learn when work finishes.
33. As Pedro, I want open sessions stored in the runtime state, so that they survive a failover.
34. As Pedro, I want to list open sessions and their objectives, so that I can see what each agent is doing.

### Contexto
35. As Pedro, I want the tool list sent to the model to stay fixed, so that the prompt cache is not invalidated.
36. As Pedro, I want the core identity in the stable prefix, so that it is cached across calls.
37. As Pedro, I want diary and history to enter only as search results, so that context stays small and clear.
38. As Pedro, I want the layer order beyond the fixed parts to stay configurable, so that I can set it after measuring.
39. As Pedro, I want tool results the answer did not use pruned after each turn, so that the conversation stays lean.

### Identidade
40. As an agent, I want my identity loaded from an identity storage that is not tied to any Mac, so that I am the same on any machine.
41. As Pedro, I want the identity encrypted by the agent's key, so that it is protected at rest.
42. As Pedro, I want the key to come from a `SecretStorage` trait (1Password, KMS…), so that it is never tied to a Mac's hardware.
43. As Pedro, I want a daemon without an agent's key to refuse to run that agent, so that identity is never exposed.
44. As an agent, I want to write to my diary asynchronously, outside the session context, so that writing does not cost context.
45. As an agent, I want a diary entry recorded only with evidence, so that the diary does not fill with noise.
46. As Pedro, I want every change to self or diary saved first as a next version, then applied by transaction, so that the self never corrupts.
47. As Pedro, I want a failed transaction rolled back with the next version kept and reported as an operational error, so that nothing is lost.
48. As Pedro, I want the evolutionary history of the self kept forever, so that I can always roll back.
49. As an agent, I want a single serialized writer for my identity, so that concurrent sessions do not collide.
50. As Pedro, I want to roll the self back to an earlier version, so that I can undo a bad change.

### Guardrails
51. As Pedro, I want a single guardrails service, so that there is one set of rules, as there is one of each agent.
52. As Pedro, I want to change the base definitions at any time and have them take effect without a restart, so that I manage them dynamically.
53. As a daemon, I want a local replica of the guardrails, so that I can decide offline.
54. As Pedro, I want a local edit merged into the replica and applied only to the projects it names, so that project rules are possible.
55. As Pedro, I want every project rule to need my approval, so that nothing loosens without me.
56. As Pedro, I want every action decided in code against the base plus the session's project rules, so that the prompt is not the only defence.
57. As Pedro, I want the principal to check guardrails before dispatching a tool to a proxy, so that the session owning the project is the one responsible.
58. As an agent, I want a denied action to come back as a clear refusal, so that I can adjust.

### Aprovações
59. As Pedro, I want actions that need me placed in an approval queue, so that I can answer from any client.
60. As Pedro, I want to be notified through a `Notifier` trait (terminal, push…), so that I know when something waits for me.
61. As an agent, I want my session to keep doing other work while an approval waits, so that one question does not freeze everything.
62. As Pedro, I want project rules, out-of-profile capability requests and new catalog proposals in the same queue, so that there is one place to decide.
63. As Pedro, I want the queue in the runtime state, so that pending approvals survive a failover.

### Ferramentas, proxy e catálogo
64. As an agent, I want base tools (read, write, edit, search, list, shell), so that I can work in projects.
65. As an agent, I want `search_tools` and `call_tool` meta-tools, so that I can use any capability in the catalog without changing the tool list.
66. As an agent, I want commands run on another machine through its proxy, so that I can work on projects anywhere.
67. As an agent, I want access through a proxy to that machine's local processes and terminals (tmux, a dev server, a long build), so that I can operate them.
68. As Pedro, I want a single catalog service holding capabilities and profiles, so that there is one index.
69. As Pedro, I want to be the one who adds and removes catalog entries, so that I control what agents can use.
70. As an agent, I want to propose a new capability through approval, so that I can ask for what I need.
71. As whoever opens a session, I want to name a profile (an `agent.md` from the catalog), so that the session gets its capabilities and instructions.
72. As an agent, I want the profile to filter what the catalog shows me, so that I see only what fits the objective.
73. As an agent, I want to request a capability outside my profile through guardrails, so that I am not stuck.

### Subagentes
74. As a session, I want to spawn subagents without identity, defined by an `agent.md`, so that I can delegate tasks.
75. As Pedro, I want each subagent to have its own profile and guardrails, so that delegation is bounded.
76. As Pedro, I want to run an independent agent (a subagent with no parent), so that I can evaluate the harness without identity or diary.

### Eventos
77. As Pedro, I want events behind an extensible `EventSource` trait, so that I can add event types over time.
78. As an agent, I want to be woken by time and schedules, so that I can act when nobody asked.
79. As an agent, I want to receive messages from the other agents, so that the three can talk to each other.
80. As an agent, I want to be woken by external triggers (webhook, file change), so that the world can reach me.
81. As Pedro, I want scheduled events stored in the runtime state, so that they survive a failover.

### Histórico
82. As Pedro, I want sessions and queries written through a `HistoryWriter` trait, so that I can target the ghola Postgres, Claude Code JSONL or the ghola2 API.
83. As Pedro, I want the local write log as the daemon's default, so that nothing depends on an external service to be recorded.
84. As an agent, I want history read through a `HistoryReader` trait and exposed as a search capability, so that I find past work without loading it.

### Modelo e observabilidade
85. As Pedro, I want the model behind a `ModelProvider` trait with only Anthropic in v1, so that the boundary exists without extra work.
86. As Pedro, I want each call's tokens, cache reads and writes, summarized reasoning and cost recorded, so that I can measure.
87. As Pedro, I want a cost ledger per session and per agent, so that I know where the money goes.
88. As an agent, I want to see my own summarized reasoning afterwards, so that I can say "I thought this" instead of reconstructing it.

### Middleware
89. As a module author, I want hooks before and after each turn and each tool, so that modules extend the loop without changing it.

## Implementation Decisions

- **Repo novo**, com o `rig` como biblioteca. O `in_a_diet` serve só de referência; nada é portado (ADR 0007).
- **Agentes únicos**, nunca duplicados e sem vínculo com máquina. Um principal por vez roda todo o runtime; os outros daemons são proxies do sistema local e ficam em espera quente (ADR 0001, 0008).
- **Failover:** lease no storage de estado; toda escrita leva o mandato e o storage recusa mandato velho. Quem assume é o primeiro proxy saudável de uma lista fixa de prioridade. Ficam recuperados os agentes livres, as sessões, a fila e os eventos. O turno interrompido recomeça sem refazer tools interrompidas (ADR 0008).
- **Três camadas de storage**, cada uma atrás de um trait:
  - identidade, encriptada pela chave do agente;
  - histórico, por `HistoryWriter` e `HistoryReader` (o log local é o padrão);
  - estado do runtime: sessões, fila, eventos agendados, lease e mandato.
- **Traits como fronteiras:** `Auth`, `SecretStorage`, `IdentityStore`, `HistoryWriter`, `HistoryReader`, o storage de estado, `Notifier`, `EventSource`, `ModelProvider` e `Hook`. Na v1 cada uma tem pelo menos um adaptador real (o modelo, só Anthropic) e um em memória.
- **Módulos do daemon:** API (HTTP para clientes, gRPC entre daemons), Autenticação, Papel, Agentes, Contexto, Identidade, Guardrails, Aprovações, Ferramentas e MCP, Capacidades por objetivo, Eventos, Middleware, Observabilidade, Modelo, Histórico e Subagentes.
- **Contexto:** a lista de tools enviada ao modelo é fixa, com as tools base mais `search_tools` e `call_tool` (ADR 0003). O núcleo da identidade fica no prefixo. Diário e histórico só entram como resultado de busca. O agente livre monta um contexto novo por consulta ou evento (ADR 0006). As demais camadas ficam configuráveis até serem medidas.
- **Identidade:** escritor único e serializado por agente. Cada escrita vai a um buffer, é salva como próxima versão e depois aplicada por transação; se falhar, há rollback, a próxima versão fica mantida e o caso vira erro operacional. O histórico evolutivo nunca é apagado. O diário só grava com evidência (ADR 0002, 0005).
- **Guardrails:** um serviço único com réplica em cada daemon. Uma edição local é mergeada à réplica e vale só para o projeto. Toda regra de projeto passa por aprovação do Pedro. A checagem fica no principal, antes de despachar, contra a base mais as regras do projeto da sessão (ADR 0004).
- **Catálogo:** um serviço único e à parte, com capacidades (tools, skills, subagentes) e perfis. Perfil e subagente são o mesmo artefato, um `agent.md`. O Pedro gerencia; os agentes propõem pela fila.
- **Sessão:** quem abre envia o agente, o objetivo, o perfil e o projeto. Há várias sessões concorrentes por agente. O agente propõe o fim e quem abriu confirma; numa sessão aberta por evento, quem confirma é o agente livre. O fim dispara um evento.
- **Aprovações:** a fila vive no storage de estado. A ação fica esperando, mas a sessão pode seguir com outras coisas.
- **Eventos na v1:** tempo, mensagem entre agentes, fim de sessão e externo (webhook, arquivo).
- **Observabilidade:** tokens, cache, raciocínio resumido e um ledger de custo, inspirado no Harness².

## Testing Decisions

- **Um bom teste** testa o comportamento externo de um módulo pela interface dele, nunca os seus detalhes internos. Um teste não pode quebrar quando a implementação muda e o comportamento não.
- **Um seam por módulo**, como o Pedro escolheu. Cada módulo é testado pela sua interface pública, com os traits de que ele depende trocados por adaptadores em memória. O modelo é um fake roteirizado. O que cada módulo cobre:
  - Papel: lease, mandato, expiração, prioridade, ex-principal voltando como proxy.
  - Identidade: próxima versão, transação, rollback, escritor único com sessões concorrentes, gate de evidência, recusa sem chave.
  - Guardrails: base + regras de projeto, réplica offline, edição local que vale só para o projeto, mudança sem reiniciar.
  - Aprovações: enfileirar, responder por qualquer cliente, sobreviver ao failover.
  - Contexto: lista de tools fixa entre perfis, núcleo no prefixo, contexto novo por consulta.
  - Agentes e sessões: abrir, concorrência, propor e confirmar o fim, evento de fim.
  - Ferramentas e MCP: meta-tools, despacho ao proxy, checagem antes do despacho.
  - Capacidades: filtro pelo perfil, pedido fora do perfil.
  - Eventos: cada tipo acorda o agente livre certo.
  - Histórico: escrita no log local, leitura por busca.
  - Observabilidade: o ledger soma o que o fake do modelo reporta.
- **Failover**: no módulo Papel, mais um teste com dois daemons no mesmo processo, dividindo um storage de estado em memória.
- **Prior art:** os testes do `in_a_diet` (50, só como referência de estilo) e os do crate `rig`. Clippy pedantic e `unsafe_code` proibido, como no `in_a_diet`.

## Out of Scope

- Evolução do self e o modo dreaming (só fica registrado que é um processo separado).
- Limite de contexto de uma sessão longa: em aberto.
- Ordem final das camadas do contexto: decide-se depois de medir.
- Adaptadores concretos além do mínimo da v1: autenticação, notificação, destinos de histórico além do log local, provedores de `SecretStorage`, provedores de modelo além da Anthropic.
- Implementar o Harness², ou os laços do ACE e do MCE.
- O `J`, a bateria de avaliação.
- O novo nome do projeto.
- Qualquer coisa do Cognia.

## Further Notes

- Desenho completo, com diagramas: `DESENHO.md`. Vocabulário: `GLOSSARY.md`. Decisões: `docs/adr/0001–0008`.
- O viés de brevidade é a razão por trás do contexto novo por consulta e da poda; não compactar por resumo é o espírito, mas a política de sessão longa está em aberto.
- A ordem do prefixo de cache da Anthropic (tools → system → mensagens) é o que motiva a lista de tools fixa. Antes de fixar as camadas, conferir na documentação (skill `claude-api`).
- A primeira fatia sai do `/to-tickets`, pelo grafo de dependências.
