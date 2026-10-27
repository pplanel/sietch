# Desenho do corpo: arquitetura e fluxos

Estado em 27/10/2026, saído do grill. Vocabulário em [GLOSSARY.md](GLOSSARY.md); decisões difíceis de reverter em [docs/adr/](docs/adr/).

Convenção: **[D]** = decidido pelo Pedro no grill. **[P]** = proposta da Liet, **a confirmar**. A primeira fatia de desenvolvimento só se decide depois que este desenho estiver aprovado.

## 1. Visão geral

```mermaid
flowchart LR
  subgraph Clientes
    CLI[CLI corpo]
    NV[nvim / outros]
  end

  subgraph PR["Daemon principal (qualquer máquina)"]
    API[API: HTTP clientes / gRPC daemons]
    AUTH[Autenticação: trait]
    AG[Agentes: livres + sessões]
    CTX[Contexto]
    ID[Identidade]
    GR[Guardrails: módulo + réplica]
    APR[Aprovações: fila]
    FER[Ferramentas e MCP: base + meta-tools]
    CAP[Capacidades por objetivo]
    EV[Eventos: trait]
    MW[Middleware: ganchos]
    OBS[Observabilidade: ledger]
    MOD[Modelo: trait]
    HIS[Histórico: leitura e escrita]
    ROLE[Papel: lease + mandato]
  end

  subgraph PX["Daemons proxy (cada máquina)"]
    LOC[Sistema local: comandos, arquivos, processos, terminais]
    STBY[Espera quente]
  end

  GS[(Serviço de guardrails único)]
  CAT[(Serviço de catálogo: capacidades e perfis agent.md)]
  IS[(Storage de identidade, encriptado)]
  RS[(Storage de estado do runtime)]
  HS[(Storage de histórico: log local, ghola, ghola2…)]
  SS[(SecretStorage)]
  LLM[(Anthropic)]
  NOT[(Notificação: trait)]

  CLI & NV -->|HTTP| API
  API --> AUTH --> AG
  AG --> CTX --> MOD --> LLM
  CTX --> ID & CAP
  ID --> IS
  ID --> SS
  AG --> FER --> GR
  GR <-->|sincroniza| GS
  GR --> APR --> NOT
  FER & CAP --> CAT
  FER -->|gRPC| LOC
  EV --> AG
  HIS <--> HS
  ROLE <--> RS
  AG -->|estado| RS
  STBY -->|lê continuamente| RS
  MW -.-> AG & FER
  OBS -.-> MOD & FER
```

## 2. Processos e lugares

| Peça | O que é | Fonte |
|---|---|---|
| Daemon | Processo de vida longa, consultável a qualquer momento. Todo daemon pode ser principal; muda só o papel. | [D] 10, 56 |
| Principal | Um por vez. Roda tudo: agentes livres, sessões, loop, tools, guardrails, eventos, fila. | [D] 54 |
| Proxy | Dá acesso ao sistema local da sua máquina (comandos, arquivos, processos e terminais) e fica em espera quente. | [D] 50, 54, 58, 59 |
| Agente | Único, nunca duplicado, não preso a máquina. | [D] 28, 51; ADR 0001 |
| Serviço de guardrails | Único; cada daemon guarda uma réplica. | [D] 15, 36; ADR 0004 |
| Serviço de catálogo | Único e à parte. Guarda capacidades e perfis (`agent.md`). O Pedro gerencia; um agente propõe por aprovação. | [D] 61, 63, 64 |
| Storage de identidade | Encriptado pela chave do agente. | [D] 13, 16; ADR 0002 |
| Storage de histórico | Leitura e escrita por traits com adaptadores; o padrão é o log local. | [D] 25, 53 |
| Storage de estado do runtime | Sessões em curso, fila de aprovações, eventos agendados, lease e mandato. | [D] 59, 62 |
| Evolução do self | Processo separado das sessões (o dreaming fica fora de escopo). | [D] 34, 39 |

## 3. Módulos do daemon

| Módulo | Responsabilidade | Fronteira (trait) | Fonte |
|---|---|---|---|
| API | HTTP para clientes; gRPC entre daemons. | — | [D] 21, 24 |
| Autenticação | Quem pode chamar a API. | `Auth` | [D] 29 |
| Papel | Lease no storage de estado; mandato (fencing) em toda escrita; promoção de proxy a principal. | — | [D] 55, 56, 60 |
| Agentes | Agentes livres e sessões; quem abre e quem encerra. | — | [D] 14, 26, 30, 32 |
| Contexto | Monta cada chamada: prefixo estável, núcleo, diário sob demanda. | — | [D] 18, 40 |
| Identidade | Núcleo; busca no diário; escritor único e serializado, versionado e transacional; gate de evidência. | `IdentityStore`, `SecretStorage` | [D] 13, 17, 34, 48; ADR 0005 |
| Guardrails | Decide cada ação contra a base única + as regras do projeto da sessão; mantém a réplica. | cliente do serviço | [D] 33, 36, 37, 51 |
| Aprovações | Fila no storage de estado; a ação espera, a sessão pode seguir. | `Notifier` | [D] 41 |
| Ferramentas e MCP | Tools base + meta-tools `search_tools` / `call_tool`; execução no principal ou no proxy da máquina-alvo. | cliente MCP, gRPC ao proxy | [D] 38, 54; ADR 0003 |
| Capacidades por objetivo | Perfil (`agent.md` do catálogo) declarado ao abrir; pedido extra vai aos guardrails. | cliente do catálogo | [D] 31, 45, 64 |
| Eventos | Fontes que acordam o agente livre. | `EventSource` | [D] 22 |
| Middleware | Ganchos antes e depois de turno e de tool. | `Hook` | [D] 48 |
| Observabilidade | Tokens, cache, raciocínio resumido, ledger de custo. | — | [D] 20, 48 |
| Modelo | Só Anthropic na v1. | `ModelProvider` | [D] 42 |
| Histórico | Escrita e leitura; a leitura vira uma capacidade de busca, e o contexto recebe só o que foi achado. | `HistoryWriter`, `HistoryReader` | [D] 25, 53 |
| Subagentes | Trabalhadores sem identidade; o agente independente é um sem pai. | — | [D] 43 |

## 4. Camadas do contexto

Fixo [D] 38: a lista de tools (base + meta-tools) vem primeiro e nunca muda por perfil. O núcleo da identidade fica no prefixo [D] 18. Diário e histórico entram só como resultado de busca [D] 18, 53.

**A ordem do resto fica para depois de medir** com a Observabilidade [D] 52. A candidata a medir: tools fixas → núcleo → combinações/guardrails em texto → perfil e objetivo → conversa → situação.

## 5. Fluxos

### 5.1 Consulta ao agente livre

```mermaid
sequenceDiagram
  participant P as Pedro (cliente)
  participant API as Principal: API
  participant AG as Agente livre
  participant CTX as Contexto
  participant M as Modelo
  participant F as Ferramentas
  participant G as Guardrails
  participant H as Histórico
  P->>API: HTTP consulta (agente=liet)
  API->>API: Auth
  API->>AG: consulta
  AG->>CTX: contexto novo
  CTX-->>AG: tools fixas + núcleo + consulta
  loop turnos
    AG->>M: chamada
    M-->>AG: resposta ou tool call
    AG->>F: tool call
    F->>G: posso?
    G-->>F: sim / não / perguntar
    F-->>AG: resultado
  end
  AG->>H: grava
  AG-->>P: resposta (stream)
```

### 5.2 Sessão com objetivo

1. Quem abre (Pedro, agente livre ou evento) envia o agente, o objetivo, o perfil (`agent.md` do catálogo) e o projeto. [D] 26, 31, 64
2. A sessão roda no principal e é gravada no storage de estado. [D] 54, 59
3. Turnos como em 5.1. Uma capacidade fora do perfil vira pedido aos guardrails e, se preciso, aprovação. [D] 31
4. O agente propõe "objetivo cumprido"; quem abriu confirma. Numa sessão aberta por evento, quem confirma é o agente livre, que pode escalar para o Pedro. [D] 26, 30
5. O fim dispara o evento "fim de sessão". [D] 22
6. O limite de contexto de uma sessão longa está **em aberto**. [D] 44

### 5.3 Evento

`EventSource` → Eventos (no principal) → agente livre do agente-alvo → contexto novo → responde, escreve no diário ou abre uma sessão. Os eventos agendados vivem no storage de estado. [D] 22, 40, 59

### 5.4 Ação com aprovação

```mermaid
sequenceDiagram
  participant F as Ferramentas
  participant G as Guardrails
  participant Q as Fila (storage de estado)
  participant N as Notificação
  participant P as Pedro
  F->>G: ação
  G-->>F: perguntar
  F->>Q: enfileira (a ação espera)
  Q->>N: avisa
  N->>P: push / terminal / …
  P->>Q: sim / não (por qualquer cliente)
  Q-->>F: decisão
```

A mesma fila recebe regras de projeto, pedidos de capacidade fora do perfil e propostas de capacidade nova para o catálogo. [D] 37, 41, 63

### 5.5 Escrita na identidade

```mermaid
sequenceDiagram
  participant A as Agente (tool assíncrona)
  participant I as Identidade
  participant B as Buffer
  participant S as Storage de identidade
  A->>I: escrever (fora do contexto)
  I->>I: gate de evidência (diário)
  I->>B: grava como próxima versão
  I->>S: aplica por transação (com mandato)
  alt falhou
    S-->>I: erro
    I->>I: rollback; próxima versão mantida; erro operacional
  end
```

Um só escritor por agente, que serializa as sessões concorrentes. O storage recusa escrita com mandato velho. [D] 32, 34, 60

### 5.6 Ferramenta noutra máquina

`cargo test` num projeto do caladan: a sessão roda no principal, e os guardrails são checados ali, contra a base + as regras do projeto da sessão → gRPC → proxy do caladan → executa → resultado. [D] 51, 54

### 5.7 Failover (migração)

```mermaid
sequenceDiagram
  participant P1 as Principal (mandato n)
  participant RS as Storage de estado
  participant X as Proxy (espera quente)
  loop saudável
    P1->>RS: renova lease, grava estado (mandato n)
    X->>RS: lê estado
  end
  Note over P1: cai ou trava
  X->>RS: lease expirou → toma lease (mandato n+1)
  X->>X: papel = principal; carrega agentes livres, sessões, fila, eventos
  X->>X: turno que estava em curso recomeça a partir do histórico
  P1-->>RS: escrita atrasada (mandato n) → recusada
  Note over P1: ao voltar, vira proxy
```

Ações com efeito do turno interrompido não se repetem sem checagem. [D] 55, 57, 59, 60

### 5.8 Guardrails mudando

O Pedro edita a base → serviço único → réplicas sincronizam. Uma edição local é mergeada à réplica e vale só para o projeto a que se refere, sempre com a aprovação do Pedro. [D] 19, 36, 37

## 6. Em aberto

| Item | Fonte |
|---|---|
| Limite de contexto de uma sessão longa | [D] 44 |
| Ordem das camadas do contexto (depois de medir) | [D] 52 |
| O perfil (`agent.md`) e a definição de subagente são o mesmo artefato? | Q64 |
| Como o principal sabe que uma ação com efeito já rodou, num turno interrompido | 5.7 |
| Ordem de prioridade entre os proxies para tomar o lease | 5.7 |
| Adaptadores concretos: autenticação, notificação, storages, `SecretStorage` | traits decididos |
| Evolução do self e dreaming | fora de escopo |
| Primeira fatia de desenvolvimento | depois de aprovar este desenho |

## 7. Inspiração do Harness²

Só inspiração [D] 48: o **middleware**, o **ledger de custo** e o **gate de evidência**.
