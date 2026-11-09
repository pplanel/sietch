# Plano de Implementação: Pacote Sensorial no Sietch (v3)

**Status:** Proposta para aprovação do Pedro (nenhum código escrito, nenhum crate criado)
**Base:** `docs/pacote-sensorial.md`, `CLAUDE.md`, `CONVENTIONS.md`, `DESIGN.md`, `GLOSSARY.md`, ADR 0001/0008/0009/0010/0011, ticket `14-proxy.md`, `Cargo.toml` e a lista real de `crates/`
**Substitui:** a v2 deste arquivo.

## Mudanças desta revisão

### v3 (diretrizes do Pedro: topologia distribuída, contabilização por camada, mídia só por referência)

1. **Topologia distribuída (§2.4).** O Daemon roda no GCP como **Leader** (é onde a FreeAgent/Liet vive e processa). A máquina física do Pedro (MacBook) roda o **Proxy** do Sietch.
   Quando o Pedro abre uma session, a FreeAgent (no Leader) acessa o Proxy da máquina dele. **O hardware (microfone, câmera, tela, fones) é tocado pelo Sense no Proxy local, nunca no Leader.**
   O pacote passa a ter **duas pontas**: a ponta de captura/reprodução no Proxy (`SenseHost`) e a ponta de consumo no Leader (`SenseGateway`, que implementa `SensoryActions`), ligadas por um **canal Sense** na session (§2.5).
   Isso **reverte** a premissa da v2 de "tudo in-process / sem protocolo de fio": a v2 continua valendo entre a FreeAgent e o `SenseGateway` (mesmo processo, no Leader), mas entre Leader e hardware há um canal de rede.
2. **Eliminada a tabela de valores fixos** de tokens (TOML ou constantes). **Nova camada intermediária de contabilização (Metering Layer, §7)** entre a GERAÇÃO da mídia e o ENVIO ao `ModelProvider`: ingere a mídia, mede tokens
   reais (`count_tokens` do provedor, cálculo calibrado por observações reais, limite superior), aplica o orçamento da FreeAgent, alimenta o Ledger e **reconcilia com `usage_metadata`**. A Metering Layer roda **no Leader**.
3. **Nenhuma mídia bruta na Session, no histórico ou no contexto (§7.9).** A mídia vai para uma **Files API** (ou armazenamento efêmero dedicado com URI referenciável) pelo estágio de **ingestão** da Metering Layer (no Leader);
   a Session/prompt/banco recebem **somente `MediaRef`** (URI + `MediaDescriptor` + metadados). O tipo do conteúdo da conversa não tem variante que aceite bytes de mídia.
4. Ciclo de vida: o serviço sensorial deixa de ser "atrelado à FreeAgent ativa na máquina local" e passa a ser **atrelado à session da FreeAgent com um Proxy com Sense anexado** (§2.3).

### v2 (correções anteriores do Pedro, ajustadas pela topologia)

1. O consumidor dos sentidos é a FreeAgent (Liet) dentro do Sietch, **não o Pi**. Removidos: UDS local, `hello`/token/`peer_cred` de socket local, golden files, "extensões TypeScript do Pi".
   (O canal Leader↔Proxy da v3 **não** é o protocolo do Pi: é um serviço gRPC do próprio Sietch, §2.5.)
2. Ciclo de vida atrelado à FreeAgent: sem FreeAgent em session, nenhum sensor toca hardware (agora vale para o Proxy: §2.3).
3. Contabilização multimodal no Ledger com conciliação via `usage_metadata` (§7).

> Nota de idioma: `CLAUDE.md` diz que tudo no repo é em inglês; este plano está em português por ser o idioma do
> pedido. Identificadores, crates e commits ficam em inglês. Ver D-12.
>
> Nota de vocabulário: o Pedro diz **Leader** e **Proxy**; o repositório (`GLOSSARY.md`, ADR 0001/0011) chama de **principal** e **follower** o daemon, e **Proxy** o *serviço* que expõe o sistema local de cada daemon.
> Neste plano: **Leader = daemon principal (GCP)**; **Proxy = serviço Proxy do daemon follower do MacBook**. Ver D-23.

---

## 0. Regras do Sietch que governam este plano

O `CLAUDE.md` diz que "o design está fechado: lacuna ou contradição é pergunta para o Pedro, não escolha em código".
O pacote sensorial **não está** em `DESIGN.md`; este plano é uma proposta de extensão e tem **portão de aprovação
(Fase 0)** antes de qualquer ticket de código. Cada novo crate e dependência precisa de aprovação explícita.

| Regra | Fonte | Consequência aqui |
|---|---|---|
| Nomes `sietch_*`, `snake_case`; um crate por fronteira real | CONVENTIONS §1, §4 | Dois crates novos (§2.1), não um por sensor; Metering Layer e `MediaStore` são módulos de `sietch_model`; o canal Sense é módulo de `sietch_transport` |
| Dependência só para baixo, sem ciclos | §2 | `sietch_sense` não conhece tonic, axum, modelo nem macOS; `sietch_model` não conhece `sietch_sense`; `sietch_transport` mapeia os tipos de fio de `sietch_sense` para gRPC |
| `foo.rs` + `foo/`, nunca `mod.rs`; `lib.rs` só declara e re-exporta | §3 | |
| Newtypes por entidade, validar na construção, enums para conjuntos fechados | §5 | `SampleRate`, `StreamId`, `CaptureId`, `Sensor`, `TokenCount`, `Provenance`, `MediaUri`, `LeaseEpoch`... |
| `thiserror` nas libs; sem `unwrap`/`expect`/`panic!`; sem `String` como erro; sem `let _ =` em fallible | §6 | Em callbacks RT o erro vira contador atômico (§3.2); erros de fio são tipados (`LinkError`) |
| Tokio só escolhido por binários/testes; libs agnósticas; nunca bloquear em async; sem guard de `std::sync::Mutex` atravessando `.await`; sem `tokio::spawn` solto | §7 | Atores em `JoinSet` com `CancellationToken`, dos dois lados do canal |
| Config tipada única; env só no módulo de config; config obrigatória ausente = erro de startup | §8 | Seções `[sense.host]` (Proxy), `[sense.gateway]` (Leader), `[metering]` e `[media_store]` (Leader), só política |
| Features aditivas | §9 | Plataforma via `cfg(target_os)`; o binário Linux do GCP não liga `sietch_sense_macos` |
| `tracing` com campos estruturados, sem `println!` | §10 | Nunca logar conteúdo de áudio/imagem nem URIs; só metadados |
| `unsafe_code = "forbid"` no workspace; override local isolado com `// SAFETY:` | §12 | D-03: só o crate de plataforma pode precisar |
| Testes determinísticos: sem rede, sem sleep, sem relógio de parede; relógio injetado | §13 | O canal é testado por `InMemoryLink` com falhas roteirizadas (§6) |
| Coisas externas são traits, cada uma com adaptador em memória | CLAUDE.md item 4 | CoreAudio, SCK, AVFoundation, TCC, **`SenseLink` (rede)**, `count_tokens`, Files API (`MediaStore`), orçamento e sink do Ledger |
| Dependências em `[workspace.dependencies]` com comentário; `cargo hakari generate` | §14 | |
| Portão: `just check` verde, colar a saída | CLAUDE.md item 6 | Aceite de toda fase |
| Conventional Commits, escopo = crate; sem `Co-Authored-By` | §17 | |
| Crate de lib novo: registrar em `fileSetForCrate` no `flake.nix` + `just bootstrap` | §17 | Entregável das Fases 1 e 4 |
| Guardrails são checados **no principal, antes do despacho**; ação negada nunca chega ao Proxy | ticket 14 | Guardrail/Approval do Sense rodam no Leader (§2.3); o Proxy só confere TCC e hardware |

---

## 1. Escopo

### 1.1 Dentro da v1

1. **Ouvido (no Proxy):** captura de microfone em PCM 16-bit mono 24 kHz, frames de 20 ms, com VAD por energia **na ponta**. Duas formas de
   consumo pela FreeAgent: **stream de frames** e **enunciado completo** (`listen` até fim de fala ou limite de duração).
2. **Boca (no Proxy):** a FreeAgent envia PCM 24 kHz mono pelo canal a um `SpeechSink`; reprodução nos fones do Mac com jitter buffer (absorve jitter de rede), `flush` para barge-in e contagem de underruns. **Não há TTS no pacote.**
3. **Olhos, tela:** quadro único sob demanda (display, janela ativa, região) via ScreenCaptureKit, no Mac.
4. **Olhos, câmera:** snapshot sob demanda via AVFoundation (sessão só ligada durante a captura), no Mac.
5. **Canal Sense Leader↔Proxy** (§2.5): serviço gRPC no `sietch_transport`, autenticado pelo `Auth`, com protocolo próprio de controle, áudio, mídia e fala.
6. **Duas pontas em `sietch_sense`:** `SenseHost` (Proxy: hardware, pipeline, TCC) e `SenseGateway` (Leader: implementa `SensoryActions`), mais `InMemoryLink` para testar as duas juntas sem rede.
7. **Fachada `Sensorium` no Leader** (§2.2): `SenseGateway` + Guardrails/Approvals/Ledger; as quatro ações sensoriais diretas que o runtime da FreeAgent chama.
8. **Ciclo de vida atrelado à session** (§2.3): o Sense só toca hardware enquanto há session da FreeAgent com Proxy anexado, com "dead-man switch" no Proxy.
9. **Camada de contabilização (Metering Layer, no Leader)** (§7): ingere a mídia na Files API, mede tokens reais, aplica orçamento, alimenta o Ledger e reconcilia com `usage_metadata`. **Sem tabela de valores fixos.**
10. **Mídia só por referência** (§7.9): `MediaStore` (Files API ou efêmero com URI), `MediaRef` na Session; nenhum byte de mídia em Session/histórico/banco.
11. **Permissões TCC no Mac** (§5): detecção, pedido explícito via CLI local, `doctor`, empacotamento assinado do Proxy.
12. **Fakes completos** de sensores, relógio, permissões, **link de rede**, `count_tokens`, `MediaStore`, orçamento e sink do Ledger: 100% da lógica roda em `just check`.

### 1.2 Fora da v1

| Item | Motivo / destino |
|---|---|
| Protocolo e extensão do Pi, UDS local | Removidos: o consumidor é a FreeAgent no Leader; o canal é gRPC Leader↔Proxy do Sietch |
| Sentidos sem session ou sem Proxy anexado | Por desenho: sem session com Proxy, nenhum hardware é tocado |
| Sensores de **vários** Proxies ao mesmo tempo na mesma session | v1: um Proxy como fonte sensorial por session (D-16) |
| Hardware no próprio Leader (GCP) | O Leader não tem hardware do Pedro; o adaptador Linux é `Unsupported` |
| Clipes de câmera/tela em vídeo | Fase 6 opcional; Metering Layer e `MediaStore` já tratam vídeo pelo mesmo caminho |
| Streaming contínuo de tela | Quadro sob demanda na v1 |
| AEC / VoiceProcessingIO | v1 assume fones (D-06) |
| STT/TTS locais, wake word, diarização | Fora do pacote |
| **Bytes de mídia na Session, histórico, contexto ou banco** | **Proibido por decisão do Pedro (v3)**: só `MediaRef` |
| Persistir mídia em disco no Proxy ou no Leader além do store efêmero | Privacidade; o Proxy não grava nada em disco |
| Re-upload de mídia expirada para reconstruir histórico | Bytes não são guardados; URI expirada vira marcador (§7.9) |
| Tabela estática de custo de tokens por mídia | **Removida por decisão do Pedro (v3)** |
| Windows/Linux reais no Proxy | Adaptador `Unsupported` só para compilar (D-10) |

---

## 2. Como o pacote se encaixa na arquitetura do Sietch

### 2.1 Layout de crates

```text
crates/
├── sietch_sense/          # NOVO. Domínio nas DUAS pontas: tipos, traits, pipeline de áudio, VAD, MediaDescriptor, tipos de fio (`wire`), trait `SenseLink`,
│                          #       `host` (SenseHost: Proxy), `gateway` (SenseGateway: Leader, implementa SensoryActions), fakes e `InMemoryLink`. Sem I/O de SO, sem tonic.
├── sietch_sense_macos/    # NOVO (Fase 4). Única casa de CoreAudio/cpal, ScreenCaptureKit, AVFoundation, TCC. Só no binário do Mac.
├── sietch_transport/      # + módulo `sense`: mapeia `sietch_sense::wire` ↔ protobuf, implementa `SenseLink` sobre o gRPC server/client do ticket 14 (depende de 14)
├── sietch_model/          # + módulos `metering` (Metering Layer) e `media_store` (MediaStore, MediaRef; Files API / efêmero) — Leader
├── sietch_observability/  # + `MeteringRecord` e escrita no Ledger (medido vs. real, proveniência, MediaRef sem bytes) — Leader
├── sietch_daemon/         # + módulo `sense`: no Leader, Sensorium (Gateway + Guardrails/Approvals/Ledger/Metering) ligado à session; no Proxy, registro do SenseHost no server gRPC; seções de config
├── sietch/                # + subcomandos `sense doctor` e `sense grant` (rodam no Mac); injeta adaptadores macOS só no build macOS
└── test_support/          # fixtures sensoriais (PCM sintético, imagens fixas), fábrica de `InMemoryLink` com FaultPlan
```

Por que dois crates novos: a fronteira `domínio ↔ SO` é real (§1): o domínio (incluindo as duas pontas e o protocolo neutro) compila e testa em Linux/CI sem `unsafe`; o crate de
plataforma é o único com `cfg(target_os = "macos")` e o único que pode precisar sobrescrever o lint de `unsafe` (D-03). Um crate por sensor seria "crate de um arquivo" (§1, proibido).
Host e Gateway ficam no mesmo crate porque compartilham tipos de fio e a trait `SenseLink`; isso permite testá-los frente a frente, em memória, sem rede.

Dependências: `sietch_common ← sietch_sense ← sietch_sense_macos`; `sietch_sense ← sietch_transport` (módulo `sense`). **`sietch_sense` não depende de `sietch_model` nem de `sietch_transport`**; `sietch_model` não depende de `sietch_sense`.
`SenseGateway` entrega `Sensed<T>` com `MediaDescriptor` ao runtime; o runtime (em `sietch_daemon`) entrega ao `MeteredProvider` um `MediaInput` (bytes transitórios + mime + `MediaDescriptor` + `SenseTicket`) e só o `MediaRef` resultante segue adiante (§7).
`MediaDescriptor` é movido para `sietch_common` (tipo neutro, sem custo de tokens) para `sietch_model` não depender de `sietch_sense` (D-02). `sietch_sense_macos` só é ligado pelo binário `sietch` do Mac por injeção; o binário do GCP não o compila (`cfg(target_os)`).

> Pergunta ao Pedro (D-02): onde vive a implementação composta do `Sensorium` (Gateway + Guardrails + Approvals + Ledger)? Proposta: trait `SensoryActions`, `SenseGateway` e `SenseHost` em `sietch_sense`;
> a composição com Guardrails/Approvals/Metering no módulo `sense` do `sietch_daemon`, que já concentra as dependências de serviços. Assim `sietch_sense` continua sem conhecer Guardrails.

### 2.2 Interface consumida pela FreeAgent (no Leader)

A FreeAgent não fala com sockets nem mensagens: chama um objeto injetado, `Sensorium`, que implementa `SensoryActions` sobre o `SenseGateway`. Interface estreita, lógica funda atrás
(guardrail, aprovação, canal, permissão TCC remota, pipeline). Esboço para revisão; assinaturas finais saem do ticket.

```rust
// sietch_sense — domínio. Esboço.
pub enum Sensor { Microphone, Speaker, Screen, Camera }

pub struct SampleRate(NonZeroU32);   // validado 8_000..=96_000
pub struct StreamId(u16);
pub struct CaptureId(u64);
pub struct SenseSessionId(Uuid);     // uma por session com Proxy anexado

/// Debug mostra só len/sample_rate; nunca amostras.
pub struct PcmFrame { pub pts_samples: u64, pub samples: Box<[i16]> }
pub struct Image { pub mime: ImageMime, pub width: u32, pub height: u32, pub bytes: Bytes }
pub struct Utterance { pub pcm: Bytes, pub sample_rate: SampleRate, pub duration: AudioDuration }

/// Descritor neutro de mídia (em sietch_common). NÃO carrega custo de tokens nem bytes.
pub enum MediaDescriptor {
    Audio { duration_ms: u64 },
    Image { width: u32, height: u32 },
    Video { duration_ms: u64, width: u32, height: u32 },
}

/// Ações sensoriais diretas, chamadas pelo runtime da FreeAgent NO LEADER. Cada uma vira mensagens no canal Sense até o Proxy.
pub trait SensoryActions: Send + Sync {
    fn listen(&self, req: ListenRequest) -> BoxFuture<'_, Result<Sensed<Utterance>, SenseError>>;
    fn hear_stream(&self, req: StreamRequest) -> BoxFuture<'_, Result<AudioFrameStream, SenseError>>;
    fn screen_snapshot(&self, req: ScreenRequest) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>>;
    fn camera_snapshot(&self, req: CameraRequest) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>>;
    fn open_speech(&self, req: SpeechRequest) -> BoxFuture<'_, Result<SpeechSink, SenseError>>; // write / flush / finish
}

/// Resultado + descritor + ticket. Os bytes em `value` são TRANSITÓRIOS no Leader (vida = chamada até a ingestão); nunca vão à Session.
pub struct Sensed<T> { pub value: T, pub media: MediaDescriptor, pub ticket: SenseTicket }
```

`SenseTicket` identifica a captura (id + sensor + instante de relógio injetado + `SenseSessionId`) e é o elo entre o evento sensorial, o `MediaRef` e o Ledger (§7.5).
**A FreeAgent não estima tokens, não consulta orçamento e não faz upload**: isso é exclusivo da camada intermediária (§7).

**Fronteira de rede (nova):**

```rust
/// Ponta de um canal Sense já autenticado e vinculado a uma session. Mensagens tipadas (sietch_sense::wire), sem protobuf.
/// Implementações: GrpcSenseLink (sietch_transport) e InMemoryLink (fakes, com FaultPlan).
pub trait SenseLink: Send + 'static {
    fn send(&mut self, msg: WireMessage) -> BoxFuture<'_, Result<(), LinkError>>;   // respeita backpressure
    fn recv(&mut self) -> BoxFuture<'_, Result<WireMessage, LinkError>>;           // None/Err ao fechar
}
```

**Fronteiras de hardware** (cada uma com adaptador macOS e in-memory), **internas ao `SenseHost` no Proxy**; o Leader não as vê:

```rust
pub trait AudioInput:  Send + 'static { fn start(&mut self, cfg: AudioInputConfig) -> Result<AudioInputStream, SenseError>; }
pub trait AudioOutput: Send + 'static { fn open(&mut self, cfg: AudioOutputConfig) -> Result<AudioOutputSink, SenseError>; }
pub trait ScreenCapture: Send + Sync { fn capture(&self, req: ScreenRequest) -> BoxFuture<'_, Result<Image, SenseError>>; }
pub trait CameraCapture: Send + Sync { fn snapshot(&self, req: CameraRequest) -> BoxFuture<'_, Result<Image, SenseError>>; }
pub trait SensePermissions: Send + Sync { fn status(&self, s: Sensor) -> PermissionStatus; fn request(&self, s: Sensor) -> BoxFuture<'_, PermissionStatus>; }
```

`AudioFrameStream` é um receiver limitado (`tokio::sync::mpsc`) de `PcmFrame` + eventos `VadEvent`, alimentado pelo `SenseGateway` a partir de `AudioFrame`/`Vad` do canal. `AudioInputStream` (Proxy) encapsula
o **consumer** do ring SPSC. O pipeline de domínio (resample, framing, VAD) é idêntico para fake e CoreAudio. Traits dyn-compatíveis usam `BoxFuture` (`futures` já no workspace), como `ModelProvider`.

`SenseError` (`thiserror`): `PermissionDenied{sensor}`, `PermissionNotDetermined{sensor}`, `ApprovalDenied{sensor}`,
`DeviceUnavailable{sensor}`, `DeviceChanged`, `Busy{sensor}`, `Unsupported{sensor}`, `Timeout{sensor}`,
`InvalidRequest(..)`, `NoSenseSource` (session sem Proxy com Sense anexado), `ProxyUnavailable`, `LinkLost`, `Protocol{..}`, `Platform{sensor, source}`.
O runtime converte em resultado legível pelo agente (ex.: "permissão de microfone negada no Mac; peça ao Pedro rodar `sietch sense grant microphone` na máquina dele").
`BudgetExceeded` e falhas de ingestão **não** são erros sensoriais: nascem na Metering Layer (`MeterError`, §7.2).

### 2.3 Ciclo de vida: session, Proxy anexado e dead-man switch

Regra do Pedro: o hardware é do Mac; a FreeAgent vive no Leader e acessa o Proxy quando o Pedro abre uma session.

**No Leader**
- O `Sensorium` (Gateway + composição) **existe enquanto há session da FreeAgent com um Proxy com Sense anexado**. Ao abrir a session, o Supervisor/runtime procura o Proxy da máquina do Pedro (§2.4); se houver `Sense` capaz, abre o canal e constrói o `Sensorium`;
  senão a FreeAgent trabalha **sem sentidos** (`NoSenseSource`, sem erro de session). Ao fechar a session (ou o Proxy sair), o `Sensorium` cancela seu `CancellationToken`, envia `Detach` e executa `MediaStore::purge_session(SenseSessionId)` (§7.9).
- O `Sensorium` **não é serviço do Registry** nem existe para todo daemon: é objeto da session.
- **Failover (ADR 0001/0009):** se o Leader cair e outro daemon assumir, o canal cai; o Proxy fecha o hardware (dead-man); o novo principal, ao reabrir a session, reanexa. **Fencing:** o `Welcome` leva o `LeaseEpoch` (ADR 0008/0009); o Proxy rejeita `Attach` de época menor que a última vista (um Leader antigo não retoma o microfone).
- **Guardrails/Approvals no Leader, antes do despacho** (ticket 14): cada ação é *ação* governada (`yes / no / ask`, ADR 0004); `ask` entra na fila de Approvals e notifica o Pedro pelo `Notifier`. Padrão proposto: `microphone` e `screen` = ask na 1ª vez por session; `camera` = ask a cada captura.
  Ordem na captura: **Guardrail (Leader) → despacho pelo canal → TCC (Proxy) → hardware (Proxy)**. Ação negada **nunca** chega ao Proxy. O orçamento de tokens e a ingestão vêm depois, na Metering Layer, no ponto de envio (§7).

**No Proxy (Mac)**
- O `SenseHost` é **passivo**: registrado no server gRPC do daemon follower (mesmo server do serviço Proxy, ticket 14) com `[sense.host] enabled`. Sem `Attach` ativo: nenhuma task sensorial, nenhum dispositivo aberto, nenhum ring alocado, nenhum poller de TCC.
- Hardware só abre sob comando do Leader (`StartMic`, `Capture`, `OpenSpeech`) e fecha ao fim da ação, em `Detach`, em queda do canal ou por **dead-man switch**: sem heartbeat do Leader por `leader_silence_timeout`, o Host fecha tudo sozinho. Indicadores do macOS (luz laranja/verde) apagam.
- Uma session de Leader por vez usa o hardware do Proxy (`Busy` para um segundo `Attach`; D-16). Hardware é recurso exclusivo.
- `health()` do Proxy inclui estado do Sense (anexado, sensores abertos, permissões, contadores) e reporta ao Leader; sem anexo, o Sense aparece como "disponível, ocioso".
- O Sense **não escreve** no runtime state (nada de áudio em `sietch_state`) em nenhuma das pontas.
- **Observability:** Ledger (no Leader) recebe só metadados (sensor, duração, dimensões, decisão do guardrail, tokens medidos/reais, proveniência, `MediaRef` sem bytes, métricas do canal), nunca conteúdo.
- **Config:** `[sense.host]` no Proxy (ring, VAD, frame, timeouts locais, dead-man, barge-in local), `[sense.gateway]` no Leader (timeouts de ação, limites de janela e de mídia), `[metering]`/`[media_store]` no Leader (§7). Env só no módulo de config.

### 2.4 Topologia distribuída

```text
        GCP                                              Mac do Pedro
 ┌────────────────────────────────────┐     gRPC       ┌─────────────────────────────────┐
 │ Daemon Sietch  (LEADER / principal) │  canal Sense   │ Daemon Sietch (follower) + PROXY │
 │  FreeAgent (Liet)                   │◄══ mTLS ═════►│  SenseHost                       │
 │  Sensorium = SenseGateway           │  (session)     │   ├ CoreAudio (mic + fones)      │
 │   + Guardrails/Approvals            │                │   ├ ScreenCaptureKit (tela)      │
 │   + Metering Layer + MediaStore ────┼──► Files API   │   ├ AVFoundation (câmera)        │
 │  Session/histórico (só MediaRef)    │   do provedor  │   └ TCC (permissões)             │
 │  Ledger (só metadados)              │                │  Notifier / aprovações p/ Pedro  │
 └────────────────────────────────────┘                └─────────────────────────────────┘
```

```mermaid
flowchart LR
  subgraph GCP["GCP — Daemon LEADER"]
    SUP[Supervisor / session]
    subgraph FA["FreeAgent (Liet)"]
      RT[runtime da FreeAgent]
      SENS["Sensorium<br/>(SenseGateway + composição)"]
    end
    GRS[Guardrails]
    APR[Approvals + Notifier]
    BUD[TokenBudget<br/>sobre Ledger/Guardrails]
    OBS[Ledger]
    SESS[(Session / histórico<br/>só MediaRef)]
    subgraph ML["Metering Layer (MeteredProvider)"]
      INSP[Inspector]
      ING[Ingestão → MediaStore → MediaRef]
      CNT[TokenCounter]
      GATE[Gate de orçamento + redução]
      REC[Reconciliador]
    end
    STORE[MediaStore<br/>Files API / efêmero]
    PROV[ModelProvider real]
    LKL[SenseLink — ponta Leader]
  end

  subgraph MAC["Mac do Pedro — PROXY (daemon follower)"]
    LKP[SenseLink — ponta Proxy]
    HOST["SenseHost<br/>atores + pipeline ring→frames→VAD"]
    TR[traits: AudioInput/Output,<br/>ScreenCapture, CameraCapture, SensePermissions]
    subgraph M["sietch_sense_macos"]
      CA[CoreAudio via cpal]
      SCK[ScreenCaptureKit]
      AVF[AVFoundation]
      TCC[TCC]
    end
  end

  SUP -->|session com Proxy anexado| FA
  RT -->|listen / snapshot / speech| SENS
  SENS --> GRS --> APR
  SENS <-->|mensagens tipadas| LKL
  LKL <==>|"gRPC + mTLS (canal Sense)"| LKP
  LKP <--> HOST --> TR
  TR -.real.-> CA & SCK & AVF & TCC
  RT -->|"MediaInput transitório + ticket"| INSP
  INSP --> ING -->|put bytes| STORE
  ING --> CNT --> GATE
  GATE <-->|reserve / settle| BUD
  GATE -->|"payload só com MediaRef"| PROV
  PROV -->|usage_metadata| REC
  REC -->|MeteringRecord| OBS
  RT -->|"só MediaRef + MediaDescriptor"| SESS
  CNT -.count_tokens.-> PROV
  PROV -.resolve URI.-> STORE
  SUP -.purge ao fechar a session.-> STORE
```

Consequências diretas da topologia:

- **Captura na ponta, processamento no Leader.** Resample, framing e VAD ficam no Proxy (menos banda, barge-in local, RT isolado do Tokio); contabilização, orçamento, Files API, Session e Ledger ficam no Leader (onde estão as credenciais do provedor, que **não** descem ao Mac).
- **Os bytes de mídia atravessam a rede Mac → GCP** (canal Sense) e só então vão do Leader ao `MediaStore`/Files API. Alternativa (upload direto do Mac) exigiria credencial do provedor no Proxy: rejeitada por padrão (D-25).
- **Latência e jitter de rede** entram no ouvido (frames chegam ao Leader com atraso) e na boca (fala chega ao Mac com jitter). Mitigações no §3.7 e em D-24.
- **Segurança:** o canal usa o `Auth` do ticket 14 (mTLS/credencial), é vinculado à session e ao `LeaseEpoch`; mídia só trafega autenticada e cifrada; nada é gravado em disco no Proxy.
- **Direção da conexão:** o Mac pode estar atrás de NAT; se o Leader não consegue discar ao Proxy, o Proxy disca ao Leader. O protocolo é neutro quanto a quem disca (§2.5; D-22).

### 2.5 Canal Sense: protocolo Leader↔Proxy

**Transporte.** Um serviço gRPC `Sense` registrado no server do ticket 14 (`sietch_transport`), autenticado pelo trait `Auth`; **um stream bidirecional de longa duração por session** (`Attach`) que multiplexa todos os fluxos.
Mensagens protobuf, mapeadas 1:1 para `sietch_sense::wire::WireMessage` (Rust puro) pelo módulo `sense` de `sietch_transport`. O protocolo não depende de quem inicia a conexão: o `Attach` é aberto pelo lado que disca, e os papéis Host/Gateway são fixos.
Mesmo server/porta do Proxy, sem porta nova; HTTP/2 dá flow control por stream e keepalive.

**Envelope:** `Frame { channel: u16, seq: u64, body: oneof }`. `channel`: 0 controle; 1 microfone (um por `StreamId`); 2 alto-falante; 3 transferência de mídia (por `CaptureId`). `seq` é monotônico por canal para detectar perda/descarte.

**Mensagens (esboço de especificação):**

| Sentido | Mensagem | Conteúdo |
|---|---|---|
| Proxy→Leader | `Hello` | `proto_version`, `host_id`, SO/build, sensores disponíveis, `PermissionStatus` por sensor, limites do host (frame, mídia) |
| Leader→Proxy | `Welcome` | `SenseSessionId`, `LeaseEpoch`, limites negociados (`max_media_bytes`, `max_frame_bytes`), `heartbeat_interval`, política de dead-man |
| ambos | `Heartbeat` | contadores (overruns, drops, underruns, frames em voo); o Host usa a ausência de heartbeat do Leader como dead-man |
| Leader→Proxy | `StartMic{stream_id, mode: Stream\|Utterance, max_duration, pre_roll, hangover}` / `StopMic` | modo `Utterance` entrega **mídia** (canal 3), modo `Stream` entrega frames (canal 1) |
| Proxy→Leader | `AudioFrame{stream_id, pts_samples, pcm_s16le}` | 480 amostras a 24 kHz por frame (20 ms) por padrão (D-24: codec) |
| Proxy→Leader | `Vad{stream_id, SpeechStart/SpeechEnd, at_sample}` | eventos do VAD na ponta |
| Leader→Proxy | `Capture{capture_id, sensor: Screen\|Camera, params}` | display/janela/região, `max_dimension`, qualidade |
| Proxy→Leader | `MediaBegin{capture_id, mime, size, descriptor, sha256}` → `MediaChunk{capture_id, index, bytes, last}` | em pedaços limitados (padrão 256 KiB, configurável); o Leader valida `size` e `sha256` |
| Proxy→Leader | `CaptureError{capture_id, code}` | `PermissionDenied`, `DeviceUnavailable`, `Timeout`, `Busy`, `Unsupported`, `Platform` |
| Leader→Proxy | `OpenSpeech{stream_id, format}` / `SpeechChunk{stream_id, seq, pcm}` / `SpeechFlush{stream_id, epoch}` / `SpeechFinish` | fala do modelo |
| Proxy→Leader | `SpeechCredit{stream_id, frames}` / `SpeechStats{underruns, buffered_ms}` | backpressure por crédito e telemetria da reprodução |
| Proxy→Leader | `PermissionChanged{sensor, status}` / `DeviceEvent{DeviceChanged\|…}` | eventos do host |
| ambos | `Detach{reason}` | fecha o hardware e a session do canal |

**Regras do protocolo:**

1. **Versão:** `Hello.proto_version` incompatível ⇒ `Detach{VersionMismatch}`; mudança de fio exige golden files em `test_support` (o canal *volta* a ter contrato de fio, ao contrário da v2).
2. **Autenticação e vínculo:** `Auth` na abertura do stream; o `Welcome` fixa `SenseSessionId` + `LeaseEpoch`; mensagem de outra session/época ⇒ `Protocol` e `Detach`. O Host rejeita `Attach` de época menor que a última.
3. **Backpressure:** voz do Mac para o Leader tem buffer limitado no Host: cheio ⇒ descarta o **mais novo** e conta (visível no `Heartbeat`), nunca bloqueia o callback RT. Fala do Leader para o Mac usa **créditos** (`SpeechCredit`) além do flow control HTTP/2.
4. **Limites validados na construção/negociação:** tamanho de frame, de chunk e de mídia (`max_media_bytes`), nº de capturas simultâneas, duração máxima de áudio; violação ⇒ erro tipado, nada de alocação sem teto.
5. **Dead-man e silêncio:** o Host fecha o hardware sem heartbeat do Leader em `leader_silence_timeout`; o Gateway marca `LinkLost` sem heartbeat do Host em `proxy_silence_timeout` e falha ações pendentes com `ProxyUnavailable`. Ambos via `Clock` injetado; valores em config (`[sense.host]`/`[sense.gateway]`).
6. **Reconexão:** v1 **não retoma** captura em curso. Queda do canal = ação falha e hardware fecha. O Gateway pode tentar reanexar com backoff enquanto a session existir; reanexação cria novo `SenseSessionId`.
7. **Ordem:** gRPC entrega em ordem; `seq` serve para detectar descartes do Host e confirmar contiguidade; `pts_samples` continua contagem de amostras (nunca relógio de parede), então o Leader reconstrói a linha do tempo independente da rede.
8. **Privacidade:** `Debug` de qualquer mensagem de dados não imprime payload; `tracing` só com ids, tamanhos, contadores.

---

## 3. Concorrência e tempo real

### 3.1 Princípio

Quatro "mundos" que nunca compartilham lock (os três primeiros no **Proxy**, o último também no **Leader**):

1. **Threads de tempo real do CoreAudio (Proxy).** Regras duras: **sem alocação, lock, syscall bloqueante, `tracing`, `.await`, clone/drop de `Arc`, nem
   `Vec::push` que realoque.** Só escrevem/leem ring SPSC pré-alocado e atualizam atômicos.
2. **Threads/filas de plataforma não-RT** (dispatch queues de SCK/AVFoundation; thread de pump de áudio) no Proxy. Podem alocar, nunca bloqueiam o Tokio.
3. **Runtime Tokio do Proxy:** atores do `SenseHost` e a ponta do `SenseLink`.
4. **Runtime Tokio do Leader:** `SenseGateway`, Metering Layer, `MediaStore`, runtime da FreeAgent. I/O de rede, de upload e de `count_tokens` é `async`.

```mermaid
flowchart LR
  subgraph PROXY["Proxy (Mac)"]
    CBIN[RT: callback de entrada] -- "SPSC rtrb f32" --> PUMP[pump std::thread: resample → frames 20ms → VAD]
    PUMP -- "mpsc limitado, try_send" --> MIC[MicActor Tokio]
    MIC --> LKP[SenseLink Proxy]
    LKP --> SPK[SpeakerActor Tokio]
    SPK -- "SPSC rtrb i16" --> CBOUT[RT: callback de saída]
  end
  LKP <== "gRPC (rede)" ==> LKL
  subgraph LEADER["Leader (GCP)"]
    LKL[SenseLink Leader] --> GW[SenseGateway]
    GW --> AGT[runtime da FreeAgent]
    AGT --> ML[Metering Layer + MediaStore]
    AGT --> GW
  end
```

### 3.2 Entrada (microfone, no Proxy)

- Adaptador (`cpal` sobre CoreAudio, D-07) abre no sample rate **nativo**. O callback RT só faz `producer.write_chunk(..)` num ring `rtrb`
  pré-alocado (≈ 2 s de `f32`, dimensionado na abertura, fora do callback).
- **Overrun:** descarta o bloco e `overruns.fetch_add(1, Relaxed)`. Sem log nem retorno de erro.
- **Erros de stream** (dispositivo removido, mudança de formato): o callback de erro grava num `AtomicU8`; o pump observa e emite `DeviceEvent{DeviceChanged}` pelo canal (+ log não-RT). Nunca engolido.
- **Sem notificação lock-based:** o pump faz polling a cada 5 ms (configurável, `Clock` injetado). Semáforo Mach rejeitado (exige `unsafe`).
- **Pump (`sense-audio-pump`, `std::thread`)**: mono → 24 kHz (`rubato`) → frames de 20 ms (480 amostras) → VAD → `pts_samples`
  (contador de amostras) → `try_send` num mpsc limitado ao `MicActor`. Cheio ⇒ descarta o mais novo e conta. Pool de buffers reutilizáveis.
- **`MicActor`** serializa frames/eventos VAD em mensagens `AudioFrame`/`Vad` e envia pelo `SenseLink`; se o link aplica backpressure, o `try_send` do pump continua descartando (RT nunca espera a rede).
- **No Leader**, o `SenseGateway` reconstrói: `hear_stream` entrega o `AudioFrameStream`; `listen` pede modo `Utterance` e o **Host acumula** de `SpeechStart` a `SpeechEnd` (ou `max_duration`), enviando o enunciado como **mídia** (canal 3) para não gastar um frame por mensagem.
- **Ciclo do dispositivo:** o microfone liga em `StartMic` e desliga em `StopMic`/fim do `listen`/`Detach`/dead-man (ator único com mpsc de comandos, **sem Mutex**).

### 3.3 Saída (fones, no Proxy)

- O Leader escreve `SpeechSink::write(PcmChunk)`: o `SenseGateway` envia `SpeechChunk` respeitando **créditos** (`SpeechCredit`) do Host; sem crédito, `write` aguarda (async, com timeout via `Clock`).
- **Jitter buffer no Proxy:** pré-carga **maior que a da v2** para absorver jitter de rede (`[sense.host.speaker] preroll_ms`, configurável; sem número fixo no plano), repetida após underrun, se configurado.
- **Callback RT de saída:** lê o ring, ajusta canais; faltou dado ⇒ silêncio + `underruns.fetch_add(1, Relaxed)`. A conversão 24 kHz → nativo ocorre **antes** do ring (lado não-RT).
- **Flush / barge-in (decisão de latência):** com o modelo no GCP, esperar o Leader mandar `SpeechFlush` custa um RTT. Por isso o Host oferece **barge-in local opcional** (`[sense.host] local_barge_in`, D-26): o VAD de ponta, ao ver fala do Pedro durante a reprodução,
  executa `flush` local imediatamente (`AtomicU32 flush_epoch`; o callback drena o ring) e **avisa** o Leader (`Vad` + `SpeechStats`); o Leader então cancela a geração. Sem `local_barge_in`, o flush segue o comando do Leader.
- Dono único: um `SpeechSink` por vez (`Busy`).
- **Áudio gerado pelo modelo** não é gravado na Session; se precisar ser referenciado, entra como `MediaRef` pelo `MediaStore` (§7.9).

### 3.4 Tela e câmera (no Proxy, não-RT)

- **ScreenCaptureKit:** `SCScreenshotManager` (macOS 14+, D-09); completion numa queue da Apple completa um `oneshot`. Codificação JPEG/PNG em `spawn_blocking`. `max_dimension` limita resolução e, por consequência, **tokens, banda de rede e tamanho de upload**: alavanca de custo que a Metering Layer aciona na redução ativa (§7.6) enviando novo `Capture` com parâmetros menores.
- **AVFoundation:** `AVCaptureSession` numa queue própria; liga, descarta N quadros de aquecimento, captura 1 quadro e **desliga**.
- O resultado vira `MediaBegin`/`MediaChunk` no canal 3. Fronteira com Tokio sempre `oneshot`/mpsc limitado com `try_send`. Timeouts via `Clock`, separados em **captura local** (Host) e **ação ponta a ponta** (Gateway, inclui rede).

### 3.5 Atores

No Proxy, um ator por sensor (task dona do estado, comandos via `mpsc`): `MicActor`, `SpeakerActor`, `ScreenActor`, `CameraActor`, mais o `LinkActor` (lê/escreve o `SenseLink`, despacha comandos, heartbeats e dead-man);
cada um com `CancellationToken` herdado do `SenseHost`, em `JoinSet`. No Leader, o `SenseGateway` tem seu `LinkActor` e tabelas de ações pendentes (`CaptureId`/`StreamId` → `oneshot`/mpsc). Sem `tokio::spawn` solto, sem estado global.
A Metering Layer **não** é ator: decorator `async` sobre `ModelProvider` que roda na task da chamada; o estado calibrado (§7.3) fica atrás de `MeterStats` com atualização por mensagem/`watch`, sem `Mutex` atravessando `.await`.
O ator de limpeza do `MediaStore` roda no `JoinSet` do Supervisor do Leader.

### 3.6 Contratos verificados pelos testes

| Contrato | Verificação sem hardware nem rede |
|---|---|
| Produtor (callback fake) não bloqueia nem aloca | O fake chama a **mesma** função de escrita no ring; teste com `#[global_allocator]` contador (R-05) |
| Overrun/underrun contados, não perdidos | Encher ring e conferir contadores |
| Flush esvazia o ring e a saída volta a tocar | Época incrementada |
| `pts_samples` monotônico/contíguo; frames de 480 | Entrada sintética 48 kHz estéreo |
| Nenhum `std::sync::Mutex` no caminho RT | Revisão; só atômicos e `rtrb` |
| Sem session/anexo, nada sensorial roda no Proxy | Teste do Host: nenhum dispositivo fake aberto antes do `Attach` nem depois do `Detach`/dead-man |
| Perda e atraso de rede não derrubam o RT nem travam o Host | `InMemoryLink` com `FaultPlan` (§6) |

### 3.7 Rede entre as pontas

- **Descartar na origem, nunca acumular:** áudio ao vivo que não cabe no link é descartado no Host (mais novo), contado e reportado; mídia (imagem/enunciado) usa backpressure do gRPC e timeout, pois é atômica.
- **Jitter de entrada:** o Gateway **não** reordena nem reamostra; entrega frames na ordem e expõe `pts_samples`; quem quiser janela de reordenação a configura no runtime. O VAD roda no Host, então `SpeechStart/End` não sofrem jitter.
- **Jitter de saída:** absorvido pelo pré-carga do jitter buffer no Host (§3.3); `SpeechStats.buffered_ms` permite ao Leader ajustar o ritmo de envio.
- **Banda:** PCM 24 kHz mono s16 ≈ 48 KB/s por sentido; o `Stream` só envia o que o VAD/política liberar; codec (Opus) é decisão D-24, não v1 por padrão.
- **Timeouts:** distintos para (a) captura local no Host, (b) trânsito de mídia, (c) ação ponta a ponta no Gateway, (d) heartbeat/dead-man; todos via `Clock`, todos em config.

---

## 4. Pipeline de áudio e VAD

PCM `s16le`, mono, **24 kHz**, frames de 20 ms (480 amostras). Configurável em `[sense.host.audio]`, validado na construção.

**VAD puro e determinístico, na ponta (Proxy):** `Vad::push(&mut self, frame: &PcmFrame) -> Option<VadEvent>` com `SpeechStart{at_sample}` / `SpeechEnd{at_sample}`.
RMS em dBFS, threshold adaptativo (piso de ruído por média móvel exponencial) e histerese; `onset_frames` (ex. 3), `hangover_ms` (ex. 500), `min_speech_ms`.
Tempo em **amostras**, nunca `Instant::now()`. Limitação: energia ≠ voz; a trait `Vad` permite trocar por Silero/WebRTC depois (R-07). Rodar na ponta economiza banda (silêncio não cruza a rede) e viabiliza barge-in local.

**Economia de tokens, de banda e de upload:** áudio enviado ao modelo é custo mensurável (§7), então o gate por VAD deixa de ser só informativo. `listen` (enunciado) **só envia fala**,
com `pre_roll_ms` e `hangover_ms` mínimos, e `max_duration` obrigatório. `hear_stream` entrega o que a política liberar e o runtime envia por **janelas** à Metering Layer (§7.8); o orçamento decide se a janela segue ao modelo.

---

## 5. Permissões TCC (macOS)

**Tudo desta seção vale para o Mac do Pedro (processo do Proxy), não para o Leader no GCP.**

### 5.1 O que cada sensor exige

| Sensor | Categoria TCC | Chave no Info.plist | Entitlement (Hardened Runtime) | API de estado / pedido |
|---|---|---|---|---|
| Microfone | Microphone | `NSMicrophoneUsageDescription` | `com.apple.security.device.audio-input` | `AVCaptureDevice.authorizationStatus(for: .audio)` / `requestAccess` |
| Fones (saída) | nenhuma | n/a | n/a | n/a |
| Câmera | Camera | `NSCameraUsageDescription` | `com.apple.security.device.camera` | `authorizationStatus(for: .video)` / `requestAccess` |
| Tela | Screen & System Audio Recording | (sem chave) | n/a | `CGPreflightScreenCaptureAccess()` / `CGRequestScreenCaptureAccess()` |

### 5.2 "Responsible process"

TCC concede ao **binário assinado** (ou app pai) **do Proxy**, não ao usuário:

1. No terminal, herda o grant do terminal; sob `launchd`, o daemon do Proxy é seu próprio sujeito TCC e precisa de `Info.plist` com as `NS*UsageDescription`
   (binário nu que toque mic/câmera é terminado ou o prompt não aparece).
2. Assinatura **ad-hoc** muda o `cdhash` a cada build ⇒ grants perdidos. Exige identidade estável (R-01).
3. Deve ser **LaunchAgent** (sessão de usuário), não LaunchDaemon: o Proxy do Mac já precisa disso para tocar mic/câmera/tela.
4. macOS 15+ pede reautorização periódica de tela: tratar `Denied` em runtime.

**Empacotamento:** bundle `Sietch.app` (ou `Info.plist` embutido via `-sectcreate __TEXT,__info_plist`), `CFBundleIdentifier` estável
(`dev.pplanel.sietch`), `codesign --options runtime` com os entitlements, mesma identidade a cada release. Script fora do cargo (`just package-macos`);
`nix build` entrega binário sem assinatura (R-02).

### 5.3 Política de runtime

- `SensePermissions::status` é síncrono, barato e não dispara prompt; o Host o informa no `Hello` e em `PermissionChanged`. `request` **só** é chamado por fluxo explícito local
  (`sietch sense grant <sensor>` **no Mac**), **nunca** como efeito de uma ação da FreeAgent vinda do Leader (o Leader não consegue disparar prompts de TCC).
- Ação com permissão `NotDetermined`/`Denied` ⇒ `CaptureError{PermissionDenied}` ao Leader, que vira `SenseError::Permission*` com dica acionável, sem travar esperando prompt.
- Checagem a cada captura (no Host) e poller de baixa frequência (5 s, `Clock`) que emite `PermissionChanged` (existe só com `Attach` ativo).
- `sietch sense doctor` (roda **no Mac**, independente do daemon): status dos 4 sensores, caminho/assinatura do binário, versão do macOS, instruções `tccutil reset`; opcionalmente testa o canal até o Leader. Sai ≠ 0 se algo necessário faltar.
- TCC real não é testável em CI: coberto por `InMemoryPermissions` e checklist manual (Fase 6).
- TCC diz "o SO deixa" (Proxy); Guardrails diz "o Pedro deixou" (Leader); o orçamento diz "cabe no custo" (Leader). Os três precisam passar.

### 5.4 Privacidade

Conteúdo capturado nunca vai a `tracing`, Ledger, History, Session, banco nem disco persistente, em nenhuma das duas máquinas. `PcmFrame`, `Image`, `Utterance` e as mensagens de dados do canal têm `Debug` manual sem dados (CONVENTIONS §8).
Teste: `format!("{:?}", frame)` não contém amostras. Notificação opcional no Mac ao abrir sensor.
**Exposições externas (novas):** (1) a mídia **cruza a rede** Mac→GCP: canal mTLS autenticado pelo `Auth`, vinculado à session e ao `LeaseEpoch`; (2) a ingestão no `MediaStore` e o `count_tokens` **enviam o conteúdo ao provedor** antes do envio real.
Por isso a ingestão só ocorre para mídia que já seria legitimamente enviada ao modelo configurado (mesmo guardrail, mesmo destino); arquivos têm TTL curto, são apagados na rejeição de orçamento e no fim da session, e a URI é capacidade sensível (não vai a `tracing`; R-18, R-21).
O Leader em memória vê a mídia crua; ela existe lá só como `MediaInput` transitório.

---

## 6. Estratégia de testes

Um seam por módulo, testes pela interface, determinísticos, relógio injetado, sem rede e sem sleep.

- **Relógio:** `sietch_common::Clock`; verificar na Fase 1 se oferece sleep/intervalo avançável; se não, lacuna ⇒ pergunta (D-08).
- **Fakes de hardware** (`sietch_sense::in_memory`, usados pelo `SenseHost`): `InMemoryAudioInput` (PCM roteirizado pelo **mesmo** ring), `InMemoryAudioOutput` (captura o que tocaria; força underrun),
  `InMemoryScreenCapture`/`InMemoryCameraCapture` (imagens/erros roteirizados), `InMemoryPermissions`.
- **`InMemoryLink` (novo):** par de pontas `SenseLink` em memória ligando `SenseHost` e `SenseGateway` **no mesmo teste**, com `FaultPlan` roteirizado pelo `Clock` fake: latência, jitter, descarte, congestionamento (link parado), queda do canal, mensagem corrompida, versão incompatível, época de lease antiga.
- **Fakes da Metering Layer** (`sietch_model::metering::in_memory`): `FakeTokenCounter`, `FakeModelProvider` (registra o payload e se foi chamado), `InMemoryMediaStore` (bytes, URIs `mem://`, TTL pelo `Clock` fake, falhas injetáveis), `InMemoryTokenBudget`, `InMemoryMeteringSink`. As fórmulas **dentro dos fakes** são dados de teste, não regras de produção.
- **Pipeline:** `pump_once` em modo "step"; nada depende do agendador do SO.
- **Fim a fim sem rede:** no `sietch_daemon`, runtime de FreeAgent fake → `Sensorium` (Gateway + Guardrails/Approvals fake) → `InMemoryLink` → `SenseHost` com sensores fake → `MeteredProvider` com fakes.
- **gRPC real:** em `sietch_transport`, testes de round-trip `wire ↔ protobuf` (golden files) e de `GrpcSenseLink` com loopback local, como o ticket 14 já prevê para o transporte; sem rede externa.
- **Hardware real e Leader↔Mac reais:** `#[ignore]` fora de `just check`, mais checklist manual.
- `unwrap`/`expect` só em testes. Dependências de teste novas só com aprovação (D-11).

---

## 7. Camada de Contabilização de Tokens e Ingestão de Mídia (Metering Layer)

*Roda no Leader (GCP).*

### 7.1 Princípio e diretrizes do Pedro

1. **Nenhum valor de custo é fixo:** nem tabela TOML, nem constante, nem "regra versionada" como fonte da verdade.
2. **Camada intermediária obrigatória** (middleware/interceptor) **entre a GERAÇÃO da mídia (Sense no Proxy → `SenseGateway` → runtime da FreeAgent) e o ENVIO efetivo ao `ModelProvider`.**
   Não existe caminho de envio que a contorne (garantia por tipo, §7.2).
3. **Mídia bruta nunca entra na Session.** A camada ingere os bytes num `MediaStore` (Files API do provedor, ex.: Google AI Studio Files API, ou armazenamento efêmero dedicado com URI referenciável)
   e substitui os bytes por um `MediaRef`. Session, histórico, prompt e banco só conhecem `MediaRef` (§7.9).

Fontes da verdade de tokens, em ordem de autoridade:

1. **`usage_metadata` do modelo** (depois do envio): o valor realmente cobrado. Verdade final.
2. **`count_tokens` do provedor** (antes do envio): medição oficial do payload exato (com a mídia referenciada por URI).
3. **Cálculo calibrado** (antes do envio, offline): função do payload (duração, dimensões, `media_resolution`) cujos coeficientes são **aprendidos das reconciliações
   passadas** (item 1) e mantidos em memória/Ledger; sem semente embutida.
4. **Limite superior de segurança** (último recurso): derivado dos limites rígidos de governança (`max_*` por turno), nunca de uma taxa de tokens suposta.

> Nota ao Pedro: números conhecidos da documentação do Google (por exemplo ~32 tok/s de áudio, 258 tokens por imagem pequena, ~263 tok/s de vídeo) ficam **fora do
> código e da config**. Servem apenas como dado de teste nos fakes, para exercitar a conciliação. Se o Pedro preferir uma semente inicial para o cálculo calibrado
> (evitar `count_tokens` no arranque a frio), isso é a decisão D-15.

### 7.2 Posição na arquitetura: `MeteredProvider`

A camada é um **decorator de `ModelProvider`** no módulo `sietch_model::metering`. O runtime da FreeAgent recebe apenas um `MeteredProvider<P>`: o provedor "cru" nunca é
exposto a quem gera mídia (construtor do cru só na composição do binário). Assim "não passar pela camada" é impossível por construção.

```rust
// sietch_model::metering e ::media_store — esboço para revisão.
pub struct TokenCount(u64);                       // newtype
pub enum Modality { Text, Audio, Image, Video }

/// Referência a uma mídia hospedada. É a ÚNICA forma de mídia que existe no conteúdo da conversa. Sem bytes.
pub struct MediaRef {
    pub uri: MediaUri,                            // URI da Files API / do store efêmero (opaca, sensível)
    pub mime: MimeType,
    pub descriptor: MediaDescriptor,              // duração / dimensões
    pub ticket: Option<SenseTicket>,
    pub content_sha256: Sha256Digest,             // identidade do conteúdo, sem o conteúdo
    pub size_bytes: u64,
    pub expires_at: Option<Instant>,              // devolvido pelo store/provedor, não fixo no código
}

/// Mídia recém-recebida do canal Sense, ainda com bytes. TRANSITÓRIO: só existe na entrada da Metering Layer; não é Serialize.
pub struct MediaInput { pub bytes: Bytes, pub mime: MimeType, pub descriptor: MediaDescriptor, pub ticket: Option<SenseTicket> }

/// Conteúdo da conversa: NÃO existe variante com bytes de mídia.
pub enum ContentPart { Text(String), Media(MediaRef) }

/// Files API (ou store efêmero). Dyn-compatível. Adaptadores: ProviderFilesStore e EphemeralLocalStore (ambos no Leader).
pub trait MediaStore: Send + Sync {
    fn put(&self, input: MediaInput, scope: SenseSessionId) -> BoxFuture<'_, Result<MediaRef, MediaStoreError>>;
    fn delete(&self, r: &MediaRef) -> BoxFuture<'_, Result<(), MediaStoreError>>;
    fn purge_session(&self, scope: SenseSessionId) -> BoxFuture<'_, Result<PurgeReport, MediaStoreError>>;
    fn capability(&self) -> StoreCapability;      // TTL máximo, tamanho máximo, tipos aceitos, se o provedor resolve a URI
}

pub enum Provenance { ProviderCounted, Calibrated { samples: u32 }, UpperBound }
pub struct TokenMeasure { pub total: TokenCount, pub by_modality: ModalityBreakdown, pub provenance: Provenance }

/// Mede o payload exato (texto + MediaRef). Não conhece sensores nem bytes.
pub trait TokenCounter: Send + Sync {
    fn measure(&self, payload: &MeteringInput<'_>) -> BoxFuture<'_, Result<TokenMeasure, MeterError>>;
}

/// Governança. Implementada em sietch_daemon sobre Ledger/Guardrails (D-17).
pub trait TokenBudget: Send + Sync {
    fn reserve(&self, scope: BudgetScope, m: &TokenMeasure) -> BoxFuture<'_, Result<Reservation, BudgetError>>;
    fn settle(&self, r: Reservation, actual: TokenCount) -> BoxFuture<'_, Result<(), BudgetError>>;
}

/// Destino dos registros. Implementada por sietch_observability.
pub trait MeteringSink: Send + Sync { fn record(&self, rec: MeteringRecord) -> BoxFuture<'_, Result<(), MeterError>>; }

/// Opções mais baratas quando não cabe (reduz resolução, encurta janela, troca tela por região).
/// Reduzir pode exigir NOVA captura no Proxy (novo `Capture` com parâmetros menores) ou reprocessar os bytes transitórios no Leader (D-25).
pub trait ReductionPolicy: Send + Sync { fn alternatives(&self, p: &MeteringInput<'_>, over_by: TokenCount) -> Vec<ReducedInput>; }

pub struct MeteredProvider<P> { inner: P, store: Box<dyn MediaStore>, counter: Box<dyn TokenCounter>, budget: Box<dyn TokenBudget>,
                                sink: Box<dyn MeteringSink>, reducer: Box<dyn ReductionPolicy>, clock: Arc<dyn Clock>, policy: MeteringPolicy }
impl<P: ModelProvider> ModelProvider for MeteredProvider<P> { /* pipeline §7.3 */ }
```

`MeteringInput` é uma visão do request já "referenciado": partes de texto e `MediaRef`, `media_resolution`, sem bytes.
`MeterError` (`thiserror`): `BudgetExceeded{needed, available}`, `CounterUnavailable{source}`, `CounterTimeout`, `UnsupportedModality{modality}`,
`Ingest{source: MediaStoreError}`, `MediaExpired{uri_hash}`, `ReconciliationMismatch`, `Sink{source}`.
`MediaStoreError`: `Unavailable`, `TooLarge`, `UnsupportedMime`, `QuotaExceeded`, `NotFound`, `Timeout`, `Io`.

### 7.3 Pipeline da camada (estágios)

Os estágios 1–5 ocorrem **antes** do envio; 6–10 **depois**.

1. **Receber:** `MeteredProvider::send` recebe o request com `MediaInput`s (bytes transitórios que chegaram do Proxy pelo canal, já com `size`/`sha256` validados, + `SenseTicket`).
2. **Inspecionar:** valida modalidades, mime, dimensões/duração e limites rígidos (`max_audio_ms_per_turn`, `max_images_per_turn`, tamanho máximo do store) **antes de qualquer I/O externo**; violação ⇒ erro imediato.
3. **Ingerir (`MediaStore::put`):** sobe cada `MediaInput` ao `MediaStore` (a partir do Leader) e obtém o `MediaRef`. **A partir daqui os bytes não existem mais no request**: o payload vira `ContentPart::Media(MediaRef)`.
   Os bytes transitórios são liberados assim que o `put` termina (ou ao fim do estágio 5, se a redução precisar deles; D-25). Falha de ingestão ⇒ `MeterError::Ingest`, nada é enviado, nada vai à Session.
4. **Medir (`TokenCounter`)** sobre o payload referenciado, com estratégia por modalidade e política (§7.4):
   a. **`ProviderCounted`:** `count_tokens` do provedor com a URI do arquivo (mesmo payload que seguirá no envio). Timeout via `Clock`. Padrão para mídia.
   b. **`Calibrated`:** se `count_tokens` estiver indisponível/cota/timeout, ou a política pedir baixa latência (janelas de `hear_stream`), usa a função calibrada (estágio 9). Exige `min_calibration_samples`.
   c. **`UpperBound`:** sem contagem confiável, assume o pior caso dos limites de governança e marca `Provenance::UpperBound`. Nunca subestima.
5. **Governar (`TokenBudget::reserve`):** reserva a medida no orçamento da FreeAgent. Se não cabe, aciona `ReductionPolicy`; cada alternativa reduzida é **re-ingerida** (via reprocessamento no Leader, ou novo `Capture` menor ao Proxy) e **re-medida** até caber ou esgotar. Esgotou ⇒ `BudgetExceeded`:
   **nada é enviado**, todos os `MediaRef` criados nesta chamada são **apagados** (`MediaStore::delete`) e a mídia é descartada.
   (Se a medida for `Calibrated`/`UpperBound`, o `put` pode ser adiado para logo antes do envio, evitando upload de mídia que será recusada; ver D-20.)
6. **Enviar:** repassa ao `inner: ModelProvider` o payload **aferido e aprovado, contendo apenas `MediaRef`s**; o adaptador do provedor referencia o arquivo por URI (`file_data`/equivalente).
   O `MeteringRecord` parcial (medida, proveniência, `MediaRef` sem bytes, `ticket`) é gravado **agora** (write-ahead).
7. **Receber resposta + `usage_metadata`:** extrai uso real por modalidade (`AUDIO`, `IMAGE`, `VIDEO`, `TEXT`), saída e pensamento. Áudio de saída e tokens de pensamento só existem aqui.
8. **Reconciliar:** compara medida × real; `delta` por modalidade. Sem detalhe por modalidade ⇒ total real + `breakdown_unavailable = true`; nunca inventa a divisão.
9. **Aprender:** o par (parâmetros do payload, real) alimenta `MeterStats` (coeficientes da função calibrada). Drift acima do limite emite `token_estimate_drift`; não aborta nada.
10. **Fechar, registrar e devolver:** `TokenBudget::settle(actual)`; `MeteringRecord` final no Ledger. Erro de envio ⇒ `settle(0)`, registro `send_failed`, e os `MediaRef` seguem o TTL
    (ou são apagados, conforme política). **O runtime recebe de volta apenas `MediaRef`s e a medição**, e é isso que ele persiste na Session (§7.9).

```mermaid
sequenceDiagram
  participant H as SenseHost (Proxy, Mac)
  participant G as SenseGateway (Leader)
  participant A as Runtime FreeAgent (Leader)
  participant ML as MeteredProvider (Metering Layer)
  participant FS as MediaStore (Files API / efêmero)
  participant C as TokenCounter
  participant B as TokenBudget
  participant M as ModelProvider (ENVIO)
  participant SS as Session / histórico
  participant L as Ledger (MeteringSink)

  A->>G: screen_snapshot (após Guardrail/Approval no Leader)
  G->>H: Capture{capture_id, params}  (canal Sense)
  H->>H: confere TCC, captura no hardware, codifica
  H-->>G: MediaBegin + MediaChunk* (bytes cruzam a rede)
  G-->>A: Sensed{value (bytes transitórios), media, ticket}
  A->>ML: send(request com MediaInput + ticket)
  ML->>ML: 1-2. receber e inspecionar (modalidade, dimensões, duração, limites)
  ML->>FS: 3. put(bytes, mime, descriptor, escopo da session)
  FS-->>ML: MediaRef{uri, descriptor, sha256, expires_at}
  Note over ML: bytes descartados; payload = texto + MediaRef
  ML->>C: 4. measure(payload referenciado)
  alt count_tokens disponível
    C->>M: count_tokens(payload com URI)
    M-->>C: total por modalidade
    C-->>ML: TokenMeasure(ProviderCounted)
  else indisponível / timeout / cota
    C-->>ML: TokenMeasure(Calibrated | UpperBound)
  end
  ML->>B: 5. reserve(medida)
  alt estoura limite
    B-->>ML: BudgetExceeded
    ML->>ML: ReductionPolicy → re-ingerir (ou novo Capture menor) e re-medir
    alt nenhuma cabe
      ML->>FS: delete(MediaRef criados)
      ML-->>A: Err(BudgetExceeded) — nada enviado
      A->>G: descarta captura
    end
  else cabe
    B-->>ML: Reservation
  end
  ML->>L: write-ahead: record(medida, proveniência, MediaRef, ticket)
  ML->>M: 6. send(payload só com MediaRef)
  M->>FS: resolve URI (lado do provedor)
  M-->>ML: response + usage_metadata
  ML->>ML: 8-9. reconciliar (medido × real, delta) e aprender (MeterStats)
  ML->>B: 10. settle(real)
  ML->>L: record(final: medido, real, delta, proveniência)
  ML-->>A: response + MediaRef[] + medição (sem bytes)
  A->>SS: persiste turno: texto + MediaRef + MediaDescriptor (nunca bytes)
```

### 7.4 Configuração (somente política, nenhum valor de token)

A antiga seção com `audio_tokens_per_second`, `image_tile_tokens` etc. **foi removida**. A seção `[metering]` é tipada, validada na construção
(ausente ⇒ erro de startup) e contém **apenas política operacional e limites de governança**:

```toml
# Esboço. Nenhum valor aqui descreve custo de token de uma mídia.
[metering]
counting_mode            = "provider_first"   # provider_first | calibrated_first | upper_bound_only
count_timeout_ms         = 1500               # via Clock injetado
min_calibration_samples  = 20                 # abaixo disso, Calibrated não é elegível
drift_alert_ratio        = 0.15                # limiar do evento token_estimate_drift
write_ahead              = true
ingest_before_measure    = true               # false = adiar o put quando a medida for Calibrated/UpperBound (D-20)

[metering.limits]                              # governança (limites do Pedro), não custo
max_audio_ms_per_turn    = 30000
max_images_per_turn      = 4
max_media_tokens_per_turn = ...                # vem do orçamento do Ledger/Guardrails (D-17)
```

Regras:

- `counting_mode` e limiares são o único conhecimento de "como contar" na config; **quanto custa** é sempre resposta do provedor ou aprendizado do Ledger.
- Provedor sem `count_tokens` (ou modalidade não suportada, ex.: áudio no Anthropic) ⇒ o adaptador declara a capacidade (`CountCapability`); a camada cai para `Calibrated`/`UpperBound` ou devolve `UnsupportedModality`.
- Persistência dos coeficientes calibrados: derivada do próprio Ledger (replay dos `MeteringRecord` no startup, limitado a N dias), **sem arquivo de config e sem tabela editável**.
- A configuração do `MediaStore` está em `[media_store]` (§7.9), também sem valores de custo.

### 7.5 Registro no Ledger e mapa de peças

| Peça | Crate | Onde roda | Natureza |
|---|---|---|---|
| `MediaDescriptor` | `sietch_common` | ambos | Tipo neutro, sem custo de token, sem bytes |
| `SenseTicket`, tipos de fio (`wire`), `SenseLink`, `SenseHost`, `SenseGateway` | `sietch_sense` | Host: Proxy; Gateway: Leader | Domínio das duas pontas |
| `GrpcSenseLink`, mapeamento protobuf | `sietch_transport` (módulo `sense`) | ambos | Rede |
| `MediaInput` (bytes transitórios), `MediaRef`, `ContentPart` | `sietch_model` | Leader | `MediaInput` não é `Serialize`; `ContentPart` sem variante com bytes |
| `MediaStore` + `ProviderFilesStore` + `EphemeralLocalStore` + fake | `sietch_model` (módulo `media_store`) | Leader | Único lugar que fala com a Files API/armazenamento efêmero |
| `TokenCounter`, `TokenBudget`, `MeteringSink`, `ReductionPolicy`, `MeteredProvider`, `MeterStats` | `sietch_model` (módulo `metering`) | Leader | Camada; `async` agnóstico de runtime |
| Adaptador de `count_tokens` por provedor | adaptador do provedor em `sietch_model` | Leader | Anthropic na v1; Gemini condicional a D-01 |
| `MeteringRecord` e implementação de `MeteringSink` | `sietch_observability` | Leader | Persistência de metadados |
| `TokenBudget`; persistência da Session com `MediaRef`; composição `Sensorium` | `sietch_daemon` / crate de sessão existente (a confirmar) | Leader | Cola |
| Adaptadores macOS | `sietch_sense_macos` | Proxy (Mac) | Plataforma |

`MeteringRecord { ticket, model, provenance, measured: TokenMeasure, actual: ModalityUsage, delta, billed_total, breakdown_unavailable, send_failed, media: Vec<MediaRefMeta>, link: Option<LinkMetrics>, reduced: Option<ReductionApplied> }`.
`MediaRefMeta` = `MediaRef` sem a URI em claro (`uri_hash`, mime, descriptor, sha256, size, expires_at). **Nunca** bytes de mídia.

### 7.6 Governança de orçamento na camada

- O **orçamento/limite de tokens** é o que as regras do Pedro já definem no Ledger/Guardrails; **este plano não inventa política**. Se o Ledger atual não expõe
  `reserve/settle`, é lacuna do design ⇒ pergunta ao Pedro (D-17), não contorno em código.
- A governança é aplicada **no ponto de envio** (estágio 5), não na captura: capturar é barato, enviar é o que custa. (Captura e transporte pela rede também custam banda; a política de limites do Gateway os restringe, §2.5.)
- Guardrail `ask` pode exibir a medida ao Pedro na aprovação ("snapshot de tela ≈ N tokens, proveniência `ProviderCounted`"). A aprovação de envio ocorre **depois** da medição e antes do envio, via `TokenBudget`/Approvals no Leader, nunca com número presumido.
- **Redução ativa** antes de recusar: reduzir `max_dimension`/`media_resolution`, encurtar janela de áudio, trocar tela inteira por região. Cada alternativa é re-ingerida e re-medida; decisão determinística e testável.
- Nenhuma mídia é reenviada em turnos seguintes sem nova medição: reaproveitar um `MediaRef` ainda válido exige `measure` sobre o `MediaRef` (sem novo upload) e novo `reserve`.

### 7.7 Testes (sem rede, sem hardware)

1. **Ordem dos estágios:** `FakeModelProvider` só é chamado depois de `put`, `measure` e `reserve`; request sem mídia também passa pela camada.
2. **Mídia só por referência no envio:** o payload recebido pelo `FakeModelProvider` contém somente `MediaRef`; nenhum byte da mídia.
3. **Ingestão:** `InMemoryMediaStore` recebe os bytes uma única vez por mídia; `MediaRef` tem `descriptor`, `sha256` e `size` corretos e `expires_at` vindo do store (não de constante).
4. **Falha de ingestão:** `put` com erro/timeout/`TooLarge` ⇒ `MeterError::Ingest`, provider **não** chamado, nada na Session, reserva não criada.
5. **Rejeição apaga:** `BudgetExceeded` ⇒ todos os `MediaRef` criados na chamada são `delete`d; redução que faz caber re-ingere o recorte, apaga o original e registra `reduced`.
6. **`ProviderCounted`:** `FakeTokenCounter` responde por modalidade ⇒ `Provenance::ProviderCounted`; valores do fake (dois fakes de números distintos provam ausência de constante).
7. **Degradação:** timeout (relógio fake avançado), erro e cota de `count_tokens` ⇒ `Calibrated` com amostras suficientes, senão `UpperBound`; nunca subestima.
8. **Reconciliação:** `usage_metadata` com detalhe por modalidade ⇒ Ledger grava medido, real e delta; sem detalhe ⇒ `breakdown_unavailable = true`.
9. **Aprendizado e drift:** `MeterStats` converge; `Calibrated` só elegível após `min_calibration_samples`; `|delta|` acima de `drift_alert_ratio` emite `token_estimate_drift`; nenhum aborta.
10. **Settle e falha de envio:** erro do provider fake ⇒ reserva liberada, registro `send_failed`; write-ahead presente.
11. **Sem valor fixo:** varredura da config de exemplo e fixtures: nenhuma chave de custo por unidade de mídia; `[metering]` ausente ⇒ erro de startup.
12. **Session sem bytes (§7.9):** após um turno com captura, a Session serializada e o dump do banco de teste contêm `MediaRef`/`MediaDescriptor` e **zero** bytes da mídia (padrão sintético); `ContentPart` não admite bytes (`trybuild`/estrutural se D-11 permitir; senão teste de serialização + revisão).
13. **Histórico com URI expirada:** `Clock` fake além de `expires_at` ⇒ replay mostra marcador `MediaExpired` com o descritor; **sem re-upload** e sem falha do replay.
14. **Ledger/`Debug`/`tracing`:** `MeteringRecord` serializado sem bytes e sem URI em claro; `Debug` de `MediaInput`/`MediaRef` não vaza dados; `count_tokens` e `put` só com o mesmo destino/modelo do envio (R-18).
15. **Purge:** fechar a session chama `purge_session` e o store fake fica vazio para aquele escopo.
16. **Anthropic:** modalidade de áudio ⇒ `UnsupportedModality` (ou `UpperBound` conforme política).
17. **Bypass impossível:** o runtime da FreeAgent só obtém `MeteredProvider`; o provider cru não é construível fora da composição.
18. **Mídia que chega pelo canal:** `MediaBegin`/`MediaChunk` do `InMemoryLink` com `size`/`sha256` errados ⇒ `Protocol`, nada ingerido; chunks acima de `max_media_bytes` ⇒ recusa sem estourar memória.

### 7.8 Streaming e áudio contínuo

Para `hear_stream` e modelos duplex, a camada opera por **janela de medição** (`MeterWindow`) no Leader: acumula os `AudioFrame` recebidos do canal por N ms ou até um limite de bytes, **ingere a janela como um arquivo no `MediaStore`**
(ou, se o transporte duplex do provedor exigir bytes no fio, usa a passagem efêmera **somente na camada de transporte**, sem tocar Session/histórico; D-20), mede (normalmente `Calibrated` por latência;
`ProviderCounted` por amostragem periódica), reserva, envia e reconcilia ao fim do turno com o `usage_metadata` acumulado. Se o orçamento esgota no meio do stream, a camada fecha a janela, sinaliza `BudgetExceeded`
e o runtime manda `StopMic` ao Proxy. Detalhe fica para a Fase 7 (modelo Live); na v1 o stream só existe com fakes.

### 7.9 Mídia por referência e persistência da Session

**Regra (Pedro):** nenhuma mídia bruta (áudio gravado, imagem de tela/câmera, vídeo) vai para a Session, histórico, contexto da conversa ou banco. Só `MediaRef` (URI + `MediaDescriptor` + metadados).
A Session vive no Leader (GCP); a regra vale tanto para a Session em memória quanto para o banco do Leader.

**Garantias por tipo:**

- `ContentPart` tem somente `Text` e `Media(MediaRef)`. `MediaRef` não tem campo de bytes. `MediaInput` (com bytes) não implementa `Serialize` nem `Clone` barato, e não pode ser colocado em `ContentPart`.
- A única função que consome `MediaInput` é `MeteredProvider` (estágio 3), que o converte em `MediaRef` e descarta os bytes.
- `Sensed<T>.value` (bytes) vive só até a ingestão. O runtime **não** guarda o `Sensed` na Session; guarda o `MediaRef` devolvido pela camada. O Proxy não guarda os bytes após enviar o último `MediaChunk`.

**O que a Session persiste por mídia:** `MediaRef { uri, mime, descriptor, ticket, content_sha256, size_bytes, expires_at }`. Dezenas de bytes em vez de megabytes; o banco não cresce com mídia.

**`MediaStore` (adaptadores, no Leader):**

| Adaptador | Quando | Observações |
|---|---|---|
| `ProviderFilesStore` | Provedor com Files API (ex.: Google AI Studio Files API; Anthropic Files, conforme disponibilidade) | URI referenciável pelo modelo; TTL e limites ditados pelo provedor e lidos de `capability()`/`expires_at`, **não fixos**; upload partindo do GCP; é a exposição externa de §5.4 |
| `EphemeralLocalStore` | Provedor sem Files API, ou política local | Diretório temporário privado **no Leader** (permissão `0700/0600`), URI `sietch-media://…`, TTL pelo `Clock`, resolvido **apenas pelo adaptador do provedor na hora do envio**; apagado ao fechar a session |
| `InMemoryMediaStore` | Testes | `mem://`, TTL via `Clock` fake, falhas injetáveis |

**Config `[media_store]`** (política, sem custo de token): `backend = "provider_files" | "ephemeral_local"`, `delete_on_session_end = true`, `delete_after_send = false|true`, `put_timeout_ms`, `max_inflight_uploads`. TTL e tamanhos máximos vêm do store, não daqui.

**Ciclo de vida e limpeza:**

1. Criação: estágio 3 (ou adiada ao estágio 6 se `ingest_before_measure = false`).
2. Uso: turnos seguintes reaproveitam o `MediaRef` enquanto válido (nova medição e nova reserva, sem novo upload).
3. Expiração: o provedor/store apaga no TTL; um ator de limpeza no `JoinSet` do Supervisor chama `delete` nos expirados e nos órfãos (`purge_session`).
4. Fim da session / `Detach` do Proxy: `purge_session(SenseSessionId)` (§2.3).
5. Rejeição de orçamento ou erro de ingestão parcial: `delete` imediato dos criados na chamada.

**Replay e histórico:** ao reconstruir o contexto, cada `Media(MediaRef)` é incluído só se `expires_at` ainda não passou (checado pelo `Clock`); caso contrário vira um marcador textual
sintético (ex.: "[imagem de tela 1920×1080, capturada em T, expirada]") montado **só do `MediaDescriptor` e do `ticket`**. Sem re-upload (os bytes não são guardados). Reter mídia por mais tempo é decisão nova (D-21), não padrão.

**Privacidade e segurança:** a URI é capacidade sensível: não vai a `tracing`; no Ledger só `uri_hash`; no banco da Session ela é necessária para o replay, então a Session é dado sensível com a mesma proteção do restante do estado (D-21 pergunta se a URI deve ser cifrada).
Arquivos ficam no escopo da `SenseSessionId` e só são resolvidos para o mesmo provedor/modelo configurado.

---

## 8. Fases

Cada fase = tickets em `.scratch/sietch/issues/NN-*.md` (com `Blocked by`), branch por ticket, Pedro faz o merge. Critério universal: **`just check` verde, saída colada**.

### Fase 0: Portão de decisões (sem código)

Pedro responde D-01, D-02, D-15, D-17, D-20, D-22, D-23 (mínimo) e aprova `sietch_sense` e `sietch_sense_macos`. ADR para as decisões difíceis de reverter:
(a) **topologia: hardware no Proxy do Mac, FreeAgent e Metering no Leader; canal Sense gRPC entre eles, Sense passivo no Proxy com dead-man e fencing por `LeaseEpoch`**; (b) Metering Layer como decorator obrigatório de `ModelProvider`, sem tabela de custos fixos, com registro multimodal no Ledger;
(c) mídia só por referência (`MediaRef`) via `MediaStore`; Session/histórico/banco nunca guardam bytes.
Aceite: ADR(s) escritos; tickets numerados com `Blocked by`.

### Fase 1: `sietch_sense`, domínio, protocolo neutro e fakes

Bloqueada por: F0.
Entregáveis: crate (`[lints] workspace = true`, `my-workspace-hack`, `fileSetForCrate`, `just bootstrap`); newtypes; `SenseError`; traits do §2.2 (`SensoryActions`, fronteiras de hardware, `SenseLink`); tipos `wire` (§2.5); `MediaDescriptor` (em `sietch_common`);
adaptadores `in_memory`; ring SPSC; `pump_once`; `Vad`; contadores. Deps novas: `rtrb`, `rubato`, `bytes`.
Aceite:
1. 48 kHz estéreo sintético ⇒ frames de 480 a 24 kHz, `pts_samples` contíguo.
2. Ring cheio incrementa `overruns` sem bloquear; saída sem dado incrementa `underruns` e preenche silêncio.
3. VAD: silêncio ⇒ nada; tom 1 s ⇒ `SpeechStart`/`SpeechEnd` nos `at_sample` esperados; ruído abaixo do piso ⇒ nada; hangover respeitado.
4. `flush` esvazia a saída; ordem preservada.
5. `Debug` de `PcmFrame`/`Image`/`Utterance` e das mensagens `wire` de dados não vaza dados.
6. Sem alocação nas escritas do produtor (R-05).
7. `cargo tree`: sem tokio-net, axum, tonic, `sietch_model` nem macOS.
8. `MediaDescriptor` correto para `Utterance` e `Image` (duração = amostras/sample_rate; dimensões da imagem).
9. Validação de `wire` (limites de frame/chunk/mídia, versão) com erros tipados.

### Fase 2: Metering Layer, `MediaStore` e registro multimodal no Ledger

Bloqueada por: F0, D-15, D-17, D-20. Não depende da F1 (o `MediaInput` é do `sietch_model`). (Pode andar em paralelo à F1.)
Entregáveis: módulos `metering` e `media_store` em `sietch_model` (`MediaRef`, `MediaInput`, `ContentPart`, `MediaStore` + `EphemeralLocalStore` + fake, `TokenCounter`, `TokenBudget`, `MeteringSink`, `ReductionPolicy`, `MeterStats`, `MeteredProvider`, `MeterError`) com fakes in-memory;
`ProviderFilesStore` e `ProviderTokenCounter` do adaptador Anthropic conforme a API oferecer (senão capacidades limitadas, com `EphemeralLocalStore` e `Calibrated`/`UpperBound`);
`MeteringRecord`/`MeteringSink` em `sietch_observability`; modelo de conteúdo da Session com `ContentPart` (sem bytes); parser tipado de `usage_metadata`; seções `[metering]` e `[media_store]` validadas. Sem dependências novas esperadas além do cliente HTTP já presente (e `sha2`, sujeito a aprovação).
Aceite: os 18 testes do §7.7; `just check` verde.

### Fase 3: `SenseHost` + `SenseGateway` + `Sensorium` sobre `InMemoryLink`

Bloqueada por: F1, F2, D-02, D-16, D-23.
Entregáveis: `SenseHost` e `SenseGateway` em `sietch_sense` (atores, `LinkActor`, heartbeats, dead-man, fencing por `LeaseEpoch`, backpressure, descarte); `InMemoryLink` com `FaultPlan`; composição `Sensorium` no módulo `sense` do `sietch_daemon`
(Guardrails/Approvals no Leader, `TokenBudget`, `MeteredProvider`, persistência de Session com `MediaRef`, ator de limpeza e `purge_session`, `health()`); ligação do Supervisor à session; seções `[sense.host]`/`[sense.gateway]`; `sense doctor`/`sense grant` (com `InMemoryPermissions`); conversão `Sensed<T>` → `MediaInput`.
Aceite (integração, tudo fake, Leader e Proxy no mesmo teste via `InMemoryLink`):
1. Sem `Attach`: nenhum dispositivo fake aberto e nenhuma task sensorial no Host; com `Attach`, o Host responde; após `Detach`, todos os fakes desligados.
2. Session sem Proxy com Sense ⇒ `NoSenseSource`, sem erro de session; a FreeAgent segue sem sentidos.
3. `listen` roteirizado ⇒ `Utterance` com início/fim nos `at_sample` esperados e `MediaDescriptor::Audio` coerente; `hear_stream` entrega frames com `pts` contíguo através do link.
4. Consumidor lento / link congestionado ⇒ frames descartados na origem e contados (visíveis no `Heartbeat`), sem travar o pump nem o Host.
5. `open_speech`: créditos respeitados; `flush` do Leader e **barge-in local** (flag `local_barge_in`) funcionam; segundo `SpeechSink` ⇒ `Busy`.
6. `screen_snapshot`/`camera_snapshot` ⇒ `MediaBegin`/`MediaChunk` reconstituídos em `Sensed<Image>` com `size`/`sha256` conferidos; falha do fake ⇒ erro tipado; chunk corrompido ⇒ `Protocol`.
7. Guardrail `ask` no Leader ⇒ aprovação pendente e **nada é despachado ao Proxy** até aprovar; `deny` ⇒ `ApprovalDenied` e o Host fake não recebe `Capture`. Aprovação de envio exibe a medida real.
8. Permissão `Denied` no Host ⇒ `PermissionDenied` com dica ("rode `sietch sense grant` no Mac"); `PermissionChanged` propagado avançando o relógio fake.
9. **Dead-man:** link silencioso por `leader_silence_timeout` ⇒ Host fecha o hardware fake; Gateway marca `LinkLost`/`ProxyUnavailable` e falha ações pendentes. Queda do link no meio de `listen`/captura ⇒ erro tipado, hardware fechado.
10. **Fencing:** `Attach` com `LeaseEpoch` menor ⇒ rejeitado; versão de protocolo incompatível ⇒ `Detach{VersionMismatch}`.
11. Captura → `MeteredProvider`: ingestão, medida, reserva, envio e `settle` nessa ordem; orçamento estourado ⇒ `BudgetExceeded`, provider fake não chamado, arquivos apagados, e redução (novo `Capture` menor) faz caber.
12. **Session e banco de teste contêm só `MediaRef`/`MediaDescriptor`; nenhum byte.** Replay após expiração mostra marcador, sem re-upload. Fechar a session executa `purge_session` e `Detach`.
13. Timeouts (captura local, trânsito, ação ponta a ponta, aprovação, `count_tokens`, `put`, heartbeat) disparam avançando o relógio fake, sem `sleep` real.
14. Ledger contém medido/real/delta/proveniência e métricas do canal por captura, **nenhum** byte de mídia nem URI em claro.

### Fase 3b: Canal Sense real em gRPC (`sietch_transport`)

Bloqueada por: F3 e o ticket **14 (Proxy/gRPC transport)**, D-22, D-23, D-24.
Entregáveis: módulo `sense` em `sietch_transport`: `.proto` do serviço `Sense`/`Attach`, mapeamento `wire ↔ protobuf`, `GrpcSenseLink`, registro do serviço no server gRPC do ticket 14, autenticação pelo `Auth`, caminho de conexão conforme D-22 (Leader disca ou Proxy disca).
Aceite: golden files de cada mensagem; round-trip `wire ↔ protobuf` sem perda; `GrpcSenseLink` em loopback local passa **os mesmos testes de integração da F3** (suíte parametrizada pelo link); `Auth` negado ⇒ sem `Attach`; limites de mensagem impostos pelo servidor; `just check` verde.

### Fase 4: Spike TCC + CoreAudio (`sietch_sense_macos`: mic e fones, Proxy no Mac)

Bloqueada por: F3, D-03, D-06, D-07.
Entregáveis: **spike (½–1 dia):** binário mínimo assinado sob `launchd`, pede microfone, grava 3 s, sai (comprova §5.2). Crate `sietch_sense_macos` (`cfg(target_os = "macos")`; fora disso só `Unsupported`);
`AudioInput`/`AudioOutput` sobre `cpal`; `SensePermissions` do microfone; injeção no binário `sietch` do Mac e registro do `SenseHost` no server do Proxy.
Aceite: (1) `just check` verde no macOS e num alvo não-macOS (o binário Linux do GCP não compila o crate macOS); (2) testes `#[ignore]`: captura 2 s a 24 kHz com RMS > piso, seno 440 Hz audível (manual), desconectar fones ⇒ `DeviceChanged` e recuperação;
(3) auditoria: callbacks RT sem alocação/lock/`tracing`/`.await`; contadores no health; (4) CPU/RAM com mic aberto anotados (meta ~15 MB, R-06); (5) latência mic→`SenseHost` (local) < 60 ms p95, anotada; a latência mic→Leader é medida separadamente na F6 (depende da rede).

### Fase 5: ScreenCaptureKit e câmera

Bloqueada por: F4.
Entregáveis: `ScreenCapture` (display, janela ativa, região; JPEG/PNG; `max_dimension`), `CameraCapture` (aquecimento + desligamento), permissões de tela/câmera, codificação em `spawn_blocking`.
Aceite: `#[ignore]` com hardware (imagem não vazia, dimensões ≤ `max_dimension`, luz da câmera apaga: manual); revogar permissão ⇒ `PermissionDenied` sem travar; **dimensões reais conferem com o `MediaDescriptor` que vai no `MediaRef`**; `just check` verde.

### Fase 6: Empacotamento, launchd, operação e teste fim a fim distribuído

Bloqueada por: F3b, F4 e F5.
Entregáveis: `just package-macos`, LaunchAgent `.plist` do Proxy, `sietch sense doctor` real (inclui checagem do canal até o Leader), doc de operação, checklist TCC (instalar limpo → prompts → reboot → grants persistem → rebuild assinado → grants persistem).
**Teste manual Leader (GCP) ↔ Proxy (Mac)**, `#[ignore]`, fora do `just check`: abrir session, `listen`, `screen_snapshot`, `camera_snapshot`, `open_speech` com barge-in; queda de rede ⇒ dead-man fecha mic/câmera; failover do Leader ⇒ reanexação com época nova; medir RTT, jitter, banda e latência ponta a ponta; Files API real (upload, `count_tokens` por URI, resposta, remoção).
Aceite: checklist e medições anexados ao ticket; `doctor` retorna 0 com tudo concedido e ≠ 0 com algo revogado ou canal indisponível. Opcional: clipe de câmera/tela (mesmo caminho, sem regra nova).

### Fase 7 (condicional a D-01): adaptador de modelo Gemini nativo

Fora da v1 acordada. Trait `LiveModel` (duplex) em `sietch_model` com adaptador Gemini como único lugar do cliente (incluindo `ProviderTokenCounter` via `count_tokens` e `ProviderFilesStore` sobre a Files API do Google AI Studio),
fake roteirizado, **conciliação real de `usage_metadata`** e `MeterWindow` do §7.8 para streaming (a Fase 2 entrega apenas tipos e fakes).
Exige revisão do `DESIGN.md` (D-42 "só Anthropic") e da identidade única da Liet (ADR 0001/0006). Não detalhar antes da resposta do Pedro.

### Grafo de bloqueios

```text
F0 ─┬→ F1 ──┐
    └→ F2 ──┴→ F3 ─┬→ F3b ──────────┐   (F3b também bloqueada pelo ticket 14)
                   └→ F4 → F5 ──────┴→ F6
                      F4 ──────────────→ F7 (condicional)
```
(F1 e F2 são independentes; F3 consome as duas; F3b e F4 podem andar em paralelo depois da F3; F6 junta rede real e hardware real.)

---

## 9. Dependências novas propostas (todas dependem de aprovação)

| Crate | Onde | Motivo | Alternativa |
|---|---|---|---|
| `rtrb` | `sietch_sense` | SPSC wait-free, sem alocação após criar | `ringbuf` |
| `rubato` | `sietch_sense` | Resample previsível fora do RT | conversão linear própria |
| `bytes` | `sietch_sense` | Buffers sem cópia | `Vec<u8>` |
| `cpal` | `sietch_sense_macos` | CoreAudio com callbacks RT sem FFI própria | `coreaudio-rs` |
| `screencapturekit` (ou `objc2-screen-capture-kit`) | `sietch_sense_macos` | SCK | FFI própria (evitar) |
| `objc2` + `objc2-av-foundation` | `sietch_sense_macos` | Câmera e TCC | idem |
| `image`/`jpeg-encoder` | `sietch_sense_macos` | Codificar quadros | `CGImageDestination` |
| `sha2` (se ainda não estiver no workspace) | `sietch_model`, `sietch_sense` | `content_sha256` do `MediaRef` e conferência de `MediaBegin` | verificar o que já existe |
| `opus` (somente se D-24 aprovar) | `sietch_sense` ou crate de codec | Reduzir banda do áudio ao vivo | PCM cru (padrão) |

**Sem dependência de rede nova própria deste plano:** `tonic`/`prost` e o server/client gRPC pertencem ao ticket 14 (`sietch_transport`) e são reaproveitados; o módulo `sense` só acrescenta um serviço.
A Metering Layer e o `MediaStore` usam o cliente HTTP já presente no adaptador do provedor (upload e `count_tokens`), `futures`/`BoxFuture`, aritmética inteira e newtypes. O `EphemeralLocalStore` usa `std::fs`/`tokio::fs` e diretório temporário (verificar `tempfile`; senão, pedir aprovação).
Todas em `[workspace.dependencies]` com comentário; `cargo hakari generate`; `cargo machete`/`cargo deny` verdes (licença do workspace é `closed`).

---

## 10. Riscos

| ID | Risco | Impacto | Mitigação |
|---|---|---|---|
| R-01 | Assinatura instável ⇒ TCC reseta a cada build do Proxy | Alto | Identidade fixa; spike F4; `doctor` |
| R-02 | `codesign` não roda no sandbox do Nix | Médio | Assinar fora do `nix build` |
| R-03 | macOS 15+ reautoriza tela periodicamente | Médio | Checar a cada captura; mensagem clara |
| R-04 | `unsafe_code = "forbid"` vs. FFI da Apple | Alto | D-03; isolar no crate de plataforma, `// SAFETY:` |
| R-05 | Provar "sem alocação no RT" é difícil | Médio | Teste com allocator contador; checklist de revisão |
| R-06 | Meta de ~15 MB de RAM irrealista | Baixo | Tratar como meta; medir |
| R-07 | VAD por energia erra com ruído | Médio | Trait `Vad` substituível; config |
| R-08 | Troca de dispositivo muda formato | Médio | `DeviceChanged` + reabertura; teste manual |
| R-09 | Sem AEC: alto-falante realimenta o mic | Médio | Premissa de fones; silenciar saída durante `listen` se necessário |
| R-10 | Sensor ligado sem o Pedro perceber | Alto | Guardrails `ask`; luzes do SO; notificação no Mac; nada persistido; dead-man; sensor só abre sob comando de session autenticada |
| R-11 | Compilação em CI/Linux (inclui o binário do GCP) | Médio | `cfg(target_os)` + `Unsupported`; crate macOS fora do build Linux |
| R-12 | Polling de 5 ms custa bateria | Baixo | Configurável; pump parado sem consumidor |
| R-13 | Imagens/áudio grandes encarecem o modelo, a banda e o upload | Médio | `max_dimension`/`max_duration`/`max_media_bytes`; Metering Layer mede e governa no envio (§7) |
| R-14 | `count_tokens` indisponível, lento, com cota ou inexistente para alguma modalidade/provedor | Médio | `Calibrated` → `UpperBound`; timeout via `Clock`; `CountCapability`; D-15/D-19 |
| R-15 | `usage_metadata` sem detalhe por modalidade | Baixo | Total real + `breakdown_unavailable`; nunca inventar |
| R-16 | Ledger atual sem reserva/fechamento de orçamento | Médio | D-17; não contornar |
| R-17 | Falha de hardware só aparece ao anexar o Proxy | Baixo | `sense doctor` independente no Mac; `Hello` informa permissões e sensores |
| R-18 | Upload e `count_tokens` expõem a mídia ao provedor antes do envio; latência extra | Médio | Só para mídia já autorizada para aquele destino; mesmo guardrail; adiar o `put` (D-20); TTL curto; apagar na rejeição |
| R-19 | Cálculo calibrado frio ou enviesado subestima custo | Médio | `min_calibration_samples`; senão `ProviderCounted`/`UpperBound`; reconciliação sempre; alerta de drift |
| R-20 | Write-ahead + reconciliação ampliam escrita no Ledger | Baixo | Registro parcial pequeno; só metadados; batching |
| R-21 | Arquivos órfãos na Files API/store (crash, rede) e URIs vazadas | Médio | `purge_session`, ator de limpeza, TTL do provedor, escopo por session, URI fora de logs, só `uri_hash` no Ledger |
| R-22 | Histórico perde contexto visual/sonoro após expiração da URI | Médio | Marcador com `MediaDescriptor`; política de reuso (D-21); o agente pode recapturar |
| R-23 | Files API do provedor com cota, limite de tamanho ou mime não suportado | Médio | `StoreCapability`; fallback `EphemeralLocalStore`; erro tipado; Fase 6 testa com o real |
| R-24 | **Latência e jitter de rede Mac↔GCP** degradam conversa de voz, barge-in e snapshots | Alto | VAD e jitter buffer na ponta; barge-in local (D-26); descarte na origem; medir na F6; região do GCP próxima do Pedro |
| R-25 | **Queda do canal no meio de uma captura/fala** | Médio | Dead-man no Host; `LinkLost` no Gateway; ações com erro tipado; sem retomada na v1; reanexação com nova `SenseSessionId` |
| R-26 | **Mac atrás de NAT/firewall: o Leader não consegue discar** | Alto | Protocolo neutro quanto a quem disca; Proxy disca ao Leader (D-22); reaproveitar o mecanismo do ticket 14/NATS (ADR 0009) |
| R-27 | **Banda e egress/ingress do GCP** com áudio e imagens contínuos | Médio | VAD na ponta, `max_*`, modo `Utterance`, sem streaming de tela na v1; medir; Opus só se D-24 |
| R-28 | **Leader obsoleto (failover) reassume hardware do Mac**, ou outro peer se anexa | Alto | `LeaseEpoch` no `Welcome` com fencing; `Auth` com mTLS; `Attach` único por Proxy; só o principal vigente |
| R-29 | **Proxy comprometido ou Mac offline** (Sense indisponível) | Médio | A FreeAgent opera sem sentidos (`NoSenseSource`); mídia vinda do Proxy é tratada como não confiável (limites, validação de `size`/`sha256`/mime, sem execução) |
| R-30 | Credenciais do provedor teriam de descer ao Mac se o upload fosse direto | Médio | Upload sempre a partir do Leader (D-25); bytes atravessam o canal Sense |

---

## 11. Decisões em aberto para o Pedro

Segundo o `CLAUDE.md`, nenhuma deve ser resolvida em código.

| ID | Pergunta | Opções | Recomendação | Bloqueia |
|---|---|---|---|---|
| D-01 | Adaptador de chamada ao Gemini (e Live) entra no Sietch? `DESIGN.md` D-42 diz "só Anthropic na v1". O modelo da FreeAgent pode ser `gemini-3.8-flash` | (A) Metering Layer, `MediaStore` e tipos de `usage_metadata` entram; chamada real Gemini fica fora; (B) adaptador Gemini em `sietch_model` | A na v1 do plano; B vira ADR e Fase 7 | F7 |
| D-02 | Onde vive a implementação composta do `Sensorium`? Onde mora `MediaDescriptor`? | (A) `SenseHost`/`SenseGateway`/traits em `sietch_sense`, composição no módulo `sense` do `sietch_daemon`, `MediaDescriptor` em `sietch_common`; (B) crate próprio | A | F3 |
| D-03 | `unsafe` para FFI da Apple vs. `forbid` do workspace | (A) crate de plataforma com tabela própria `deny` + `allow` no módulo FFI; (B) só wrappers seguros; (C) processo auxiliar | B se bastar; senão A. Decidir após spike F4 | F4 |
| D-04 | **RESOLVIDA pelo Pedro:** o hardware é o do Proxy da máquina local do Pedro, acessado pela FreeAgent do Leader através do canal da session | — | Incorporada (§2.3–§2.5) | — |
| D-05 | Sentidos viram também tools genéricas de agente (`call_tool`)? ADR 0003 congela tools | (A) não: ações sensoriais diretas da FreeAgent; (B) sim | A | escopo |
| D-06 | AEC | (A) premissa de fones; (B) VoiceProcessingIO | A | F4 |
| D-07 | Biblioteca de áudio/resample | (A) `cpal`+`rubato`; (B) `coreaudio-rs` | A | F1/F4 |
| D-08 | `Clock` oferece sleep/intervalo avançável? | confirmar na F1 | ampliar em ticket próprio se faltar | F1 |
| D-09 | macOS mínimo | 14 vs 13 | 14+ | F5 |
| D-10 | Alvos além de macOS para o Proxy | stub vs excluir crate | stub | F4 |
| D-11 | Dependências de teste novas (`proptest`, `trybuild`) | sim/não | `trybuild` só se aprovado; senão teste de serialização + revisão | F1/F2 |
| D-12 | Idioma dos docs | traduzir ao virar ADR/ticket vs exceção | traduzir | F0 |
| D-13 | Política de consentimento padrão (mic/tela ask 1×; câmera ask sempre) e notificação no Mac | confirmar | como descrito em §2.3 | F3 |
| D-14 | Empacotamento (`.app` vs `Info.plist` embutido) e identidade de assinatura do Proxy | — | bundle com Developer ID/Apple Development | F4 |
| D-15 | **Cold start do cálculo calibrado:** sem tabela fixa, a 1ª medição usa `count_tokens` ou `UpperBound`. Aceitar? Ou autorizar uma semente inicial (da doc do provedor) só para o arranque? | (A) sem semente; (B) semente interna no adaptador, sempre sobrescrita pela calibração | A | F2 |
| D-16 | **Exclusividade do hardware:** um `Attach` por Proxy; session com **mais de um** Proxy (ex.: MacBook e outro Mac)? Quem é a fonte sensorial da session? | (A) um Proxy por session, o da máquina em que o Pedro abriu a session; segundo `Attach` ⇒ `Busy`; (B) vários, com seleção por sensor | A | F3 |
| D-17 | O Ledger/Guardrails atuais têm `reserve/settle` de orçamento de tokens? | (A) usar o existente; (B) ampliar em ticket próprio | A se existir; senão B | F2 |
| D-18 | Metering Layer é decorator obrigatório de todo envio ao `ModelProvider` ou só de requests multimodais? | (A) sempre; (B) só multimodal | A | F2 |
| D-19 | Política de `count_tokens`: o provedor oferece a API para as modalidades usadas? Cota, custo e privacidade aceitáveis? | confirmar com a doc/conta do provedor | `provider_first` para imagem; `calibrated_first` para janelas de áudio | F2 |
| D-20 | **Files API / `MediaStore`:** (i) backend padrão; (ii) ingerir **antes** de medir ou **adiar** o `put` até a reserva; (iii) apagar logo após o envio ou manter até TTL/fim da session; (iv) áudio duplex/Live: arquivo por janela ou passagem efêmera só no transporte | A/B por item | (i) `provider_files` quando houver, senão `ephemeral_local`; (ii) antes de medir para imagem, adiar para janelas de áudio; (iii) manter até fim da session; (iv) passagem efêmera no transporte | F2 |
| D-21 | **Persistência da Session:** URI em claro (necessária ao replay) ou cifrada? Histórico com URI expirada: só marcador ou retenção maior sob decisão explícita? | confirmar | URI em claro no estado protegido do Leader, `uri_hash` no Ledger; só marcador | F3 |
| D-22 | **Direção e caminho da conexão Leader↔Proxy:** o Mac está atrás de NAT? O Leader disca ao Proxy (como o ticket 14 supõe) ou o Proxy disca ao Leader e o Leader usa o stream já aberto? Há VPN/overlay (ex.: Tailscale) ou NATS (ADR 0009) no caminho? | (A) Leader disca (rede alcançável); (B) Proxy disca, stream reverso sobre o mesmo `Attach`; (C) via NATS | B se houver NAT; protocolo já é neutro | F3b |
| D-23 | **Onde o Sense se registra e vocabulário:** (i) serviço gRPC `Sense` separado no server do Proxy ou parte do serviço Proxy do ticket 14? (ii) o MacBook roda um daemon follower completo ou só o Proxy? (iii) confirmar Leader=principal, Proxy=serviço do follower (GLOSSARY/ADR 0001/0011) | A/B | (i) serviço `Sense` separado no mesmo server; (ii) daemon follower com `[sense.host] enabled`; (iii) confirmar | F0/F3 |
| D-24 | **Áudio na rede:** PCM s16 24 kHz cru (≈ 48 KB/s) ou Opus? Tamanho do frame no fio (1×20 ms ou lotes)? Pré-carga do jitter buffer de saída? | (A) PCM cru na v1; (B) Opus | A; medir na F6 antes de decidir B | F3b/F6 |
| D-25 | **Caminho da mídia até a Files API:** sempre Mac → Leader → Files API (credencial só no Leader), ou upload direto do Mac por URL pré-assinada/resumable gerada pelo Leader? E, na redução ativa, reprocessar bytes no Leader ou pedir nova captura menor ao Proxy? | (A) via Leader; (B) direto com URL pré-assinada | A (credencial não sai do Leader); redução: nova captura menor quando possível | F2/F3 |
| D-26 | **Barge-in e dead-man:** habilitar `local_barge_in` no Host (flush local imediato) ou só por comando do Leader (custa um RTT)? Quais timeouts de heartbeat/dead-man (valores só em config)? | (A) local + aviso ao Leader; (B) só Leader | A | F3 |

---

## 12. Resumo executivo

- **Topologia (v3):** o Leader (daemon principal no GCP) abriga a FreeAgent (Liet), a Metering Layer, o `MediaStore`, a Session e o Ledger. O **Proxy do Mac do Pedro** abriga o `SenseHost`, que toca o hardware (CoreAudio, ScreenCaptureKit, AVFoundation, TCC).
  Os dois falam por um **canal Sense gRPC** (serviço no `sietch_transport`, autenticado pelo `Auth`, vinculado à session e ao `LeaseEpoch`), com `InMemoryLink` para testar tudo sem rede.
- Dois crates novos: `sietch_sense` (domínio das duas pontas: `SenseHost`, `SenseGateway`, protocolo neutro, pipeline, VAD, fakes; sem SO e sem tonic) e `sietch_sense_macos` (só no Mac). A FreeAgent segue chamando ações diretas (`listen`, `screen_snapshot`, `camera_snapshot`, `open_speech`) num `Sensorium` no Leader.
- **Guardrails e Approvals no Leader, antes do despacho**; TCC e hardware no Proxy; orçamento na Metering Layer. Sense passivo no Proxy: sem session com `Attach`, nenhum dispositivo abre; **dead-man switch** fecha o hardware se o Leader sumir; `LeaseEpoch` impede Leader obsoleto de reassumir.
- Captura, resample, framing e VAD na ponta (RT isolado do Tokio por ring SPSC `rtrb`); descarte na origem, créditos para fala, jitter buffer e barge-in local opcional contra latência de rede.
- **Camada intermediária de contabilização:** `MeteredProvider` (decorator obrigatório de `ModelProvider`) entre a geração e o envio. Ingere a mídia no `MediaStore`, mede tokens reais (`count_tokens` → calibrado por reconciliações → limite superior), reserva orçamento (com redução ativa),
  envia só referências, grava no Ledger com proveniência e reconcilia com `usage_metadata`. **Nenhum valor fixo de token** em config ou código.
- **Mídia só por referência:** áudio, imagem e vídeo vão para a Files API (ou store efêmero com URI) a partir do Leader; Session, histórico, contexto e banco guardam apenas `MediaRef`. `ContentPart` não admite bytes; URIs expiradas viram marcadores; fechar a session apaga os arquivos.
- TCC continua como risco operacional principal, agora **no Mac do Pedro**: assinatura estável, LaunchAgent, `Info.plist`, grant só por fluxo local explícito; spike na Fase 4.
- Fases: F0–F7 mais **F3b** (gRPC real, depende do ticket 14); F1 e F2 em paralelo; `just check` verde em todas; hardware, rede real e Files API real em `#[ignore]` e checklist manual (F6).
- Pedro precisa decidir primeiro D-01, D-02, D-15, D-17, D-18, D-19, D-20, D-21, **D-22, D-23, D-24, D-25 e D-26**.
