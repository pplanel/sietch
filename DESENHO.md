# Desenho do corpo: arquitetura e fluxos

Estado em 27/10/2026, saído do grill. Vocabulário em [GLOSSARY.md](GLOSSARY.md); decisões difíceis de reverter em [docs/adr/](docs/adr/).

Convenção: **[D]** = decidido pelo Pedro no grill. **[P]** = proposta da Liet para fechar uma lacuna do desenho, **a confirmar**. A primeira fatia de desenvolvimento só se decide depois que este desenho estiver aprovado.

## 1. Visão geral

```mermaid
flowchart LR
  subgraph Clientes
    CLI[CLI corpo]
    NV[nvim / outros]
  end

  subgraph DA["Daemon (onde a Liet está)"]
    API[API: HTTP clientes / gRPC daemons]
    AUTH[Autenticação: trait]
    AG[Agentes: livre + sessões]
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
    HIS[Histórico: trait de escrita]
  end

  subgraph DB["Daemon proxy (outra máquina)"]
    PX[Execução local de ferramentas]
  end

  GS[(Serviço de guardrails único)]
  IS[(Storage de identidade, encriptado)]
  SS[(SecretStorage: 1Password, KMS…)]
  HS[(Destinos do histórico: log local, Postgres ghola, JSONL, ghola2)]
  CAT[(MCP do catálogo: tools, skills, subagentes)]
  LLM[(Anthropic)]
  NOT[(Notificação: trait)]

  CLI & NV -->|HTTP| API
  API --> AUTH --> AG
  AG --> CTX
  CTX --> ID & CAP & MOD
  ID --> IS
  ID --> SS
  AG --> FER --> GR
  GR <-->|sincroniza| GS
  GR --> APR --> NOT
  FER --> CAT
  FER -->|gRPC| PX
  EV --> AG
  AG --> HIS --> HS
  MOD --> LLM
  MW -.-> AG & FER
  OBS -.-> MOD & FER
  API <-->|gRPC: migração, mensagens| DB
```

## 2. Processos e lugares

| Peça | O que é | Fonte |
|---|---|---|
| Daemon | Processo de vida longa, consultável a qualquer momento. Abre sessões sob demanda. Hospeda vários agentes ou um só (`corpo --as liet`). | [D] 10, 12 |
| Agente | Único, nunca duplicado; está num daemon por vez. | [D] 28, ADR 0001 |
| Proxy | Daemon numa máquina onde o agente não está; dá acesso àquela máquina. | [D] 28 |
| Serviço de guardrails | Único. Cada daemon tem uma réplica local. | [D] 15, 19, 36; ADR 0004 |
| Storage de identidade | Separado do histórico; encriptado pela chave do agente. | [D] 13, 16; ADR 0002 |
| Destinos do histórico | Atrás de um trait; o padrão do daemon é o log local de escrita. | [D] 25 |
| Evolução do self | Processo separado das sessões (dreaming fora de escopo). | [D] 34, 39 |

## 3. Módulos do daemon

| Módulo | Responsabilidade | Fronteira (trait) | Fonte |
|---|---|---|---|
| API | HTTP para clientes; gRPC entre daemons. | — | [D] 21, 24 |
| Autenticação | Quem pode chamar a API. | `Auth` (mTLS, token, airshell…) | [D] 29 |
| Agentes | Agente livre e sessões; quem abre e quem encerra. | — | [D] 14, 26, 30, 32 |
| Contexto | Monta o contexto de cada chamada: prefixo estável, núcleo da identidade, diário sob demanda, situação. | — | [D] 18, 40 |
| Identidade | Leitura do núcleo; busca no diário; escrita única e serializada, versionada e transacional; gate de evidência no diário. | `IdentityStore`, `SecretStorage` | [D] 13, 17, 34, 48; ADR 0005 |
| Guardrails | Decide cada ação contra a base única + regras do projeto; mantém a réplica. | cliente do serviço | [D] 5, 33, 36, 37 |
| Aprovações | Fila na API; a ação espera e a sessão pode seguir. | `Notifier` | [D] 41 |
| Ferramentas e MCP | Tools base + meta-tools `search_tools` / `call_tool`; execução local ou no proxy. | cliente MCP | [D] 35, 38; ADR 0003 |
| Capacidades por objetivo | Perfil declarado ao abrir; filtra o catálogo; pedido extra vai aos guardrails. | — | [D] 31, 45 |
| Eventos | Fontes que acordam o agente livre. | `EventSource` (tempo, mensagem entre agentes, fim de sessão, externo) | [D] 22 |
| Middleware | Ganchos antes e depois de turno e de tool, para os módulos se estenderem. | `Hook` | [D] 48 |
| Observabilidade | Tokens, cache, raciocínio resumido, ledger de custo. | — | [D] 20, 48 |
| Modelo | Chamada ao provedor; só Anthropic na v1. | `ModelProvider` | [D] 42 |
| Histórico | Grava sessões e consultas. | `HistoryWriter` (log local padrão; Postgres ghola; JSONL Claude Code; API ghola2) | [D] 25 |
| Subagentes | Trabalhadores sem identidade; o agente independente é um sem pai. | — | [D] 43 |

## 4. Camadas do contexto

Do mais estável ao mais volátil, na ordem do prefixo de cache da Anthropic (tools → system → mensagens):

1. **Tools fixas**: base + meta-tools do catálogo. Nunca mudam por perfil. [D] 38
2. **Núcleo da identidade** (system). [D] 18
3. **Combinações e guardrails em texto**: o que o agente precisa saber das regras que valem para ele. A imposição continua no código. [P]
4. **Perfil e objetivo** da sessão. [P]
5. **Conversa** da sessão (no agente livre, só a consulta ou o evento atual). [D] 40
6. **Situação** (data, hora, lugar, tempo desde a última mensagem) no fim. [P, herdado como ideia do `situation.rs`]

Diário e histórico entram só como resultado de busca, no fim. [D] 18

## 5. Fluxos

### 5.1 Consulta ao agente livre

```mermaid
sequenceDiagram
  participant P as Pedro (cliente)
  participant API
  participant AG as Agente livre
  participant CTX as Contexto
  participant M as Modelo
  participant F as Ferramentas
  participant G as Guardrails
  participant H as Histórico
  P->>API: HTTP consulta (agente=liet)
  API->>API: Auth
  API->>AG: consulta
  AG->>CTX: montar contexto novo
  CTX-->>AG: tools fixas + núcleo + consulta + situação
  loop turnos
    AG->>M: chamada
    M-->>AG: resposta ou tool call
    AG->>F: tool call
    F->>G: posso?
    G-->>F: sim / não / perguntar
    F-->>AG: resultado
  end
  AG->>H: grava consulta e resposta
  AG-->>P: resposta (stream)
```

### 5.2 Sessão com objetivo

1. Quem abre (Pedro, agente livre ou evento) envia o agente, o objetivo e o perfil. [D] 26, 31
2. Capacidades filtra o catálogo pelo perfil. [D] 45
3. Turnos como em 5.1; capacidade fora do perfil vira pedido aos guardrails e, se preciso, aprovação. [D] 31
4. O agente propõe "objetivo cumprido"; quem abriu confirma. Numa sessão aberta por evento, quem confirma é o agente livre, que pode escalar para o Pedro. [D] 26, 30
5. O fim da sessão dispara o evento "fim de sessão". [D] 22, 26
6. Uma sessão chegando perto do limite de contexto: **em aberto**. [D] 44

### 5.3 Evento

`EventSource` → Eventos → agente livre do agente-alvo → contexto novo (5.1) → responde, escreve no diário ou abre uma sessão (5.2). [D] 22, 40

Mensagem de outro agente: se o destino está em outro daemon, vai por gRPC. [P]

### 5.4 Ação com aprovação

```mermaid
sequenceDiagram
  participant F as Ferramentas
  participant G as Guardrails
  participant Q as Fila de aprovações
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

A mesma fila recebe as regras de projeto propostas e os pedidos de capacidade fora do perfil. [D] 37, 41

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
  I->>S: aplica por transação
  alt falhou
    S-->>I: erro
    I->>I: rollback; próxima versão mantida; erro operacional
  end
```

Um só escritor por agente, que serializa as sessões concorrentes. [D] 32, 34

### 5.6 Ferramenta em outra máquina

Agente no daemon A → Ferramentas → guardrails → gRPC → proxy B → executa → resultado. [D] 28

Onde se checa: o guardrails é único [D] 33, mas falta decidir se a checagem é feita em A, em B ou nos dois. [P: em A, com as regras do projeto de destino]

### 5.7 Migração

O agente vai do daemon A para o B pelo gRPC, sem nunca existir nos dois [D] 28. O protocolo está **em aberto**. [P: A para de aceitar entrada, espera os turnos em curso, transfere o estado das sessões abertas e confirma; só então B passa a atender]

### 5.8 Guardrails mudando

O Pedro edita a base → serviço único → réplicas sincronizam. Uma edição local entra na réplica e vale só para o projeto a que se refere. [D] 19, 36

## 6. Em aberto

| Item | Fonte |
|---|---|
| Limite de contexto de uma sessão longa | [D] 44 em aberto |
| Protocolo de migração e o que acontece com as sessões abertas | 5.7 |
| Onde se checam os guardrails numa ferramenta em proxy | 5.6 |
| Camadas 3, 4 e 6 do contexto | §4 [P] |
| Leitura do histórico (o agente livre lê "todas as sessões"): por qual caminho? Hoje é o MCP do ghola | [P: uma capacidade de busca no catálogo] |
| Onde roda o MCP do catálogo (dentro do daemon ou à parte) | — |
| Formato do perfil | — |
| Adaptadores concretos: autenticação, notificação, histórico além do log local, `SecretStorage` | [D] traits; adaptadores a escolher |
| Evolução do self e dreaming | fora de escopo |
| Primeira fatia de desenvolvimento | depois de aprovar este desenho |

## 7. Inspiração do Harness²

Só inspiração, sem implementar nada [D] 48: o **middleware** (ganchos no ciclo de vida), o **ledger de custo** (na Observabilidade) e o **gate de evidência** (o diário só grava com evidência).
