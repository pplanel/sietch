# Corpo

O runtime próprio em que Liet, Duncan e Thufir vivem, sem depender do Claude Code. Este glossário fixa a língua do desenho dos componentes do corpo e do seu workflow de runtime.

## Agentes

**Agente**:
Liet, Duncan ou Thufir. Cada um é único: existe num só lugar por vez e nunca é duplicado.
_Evitar_: instância, persona, cópia

**Agente livre**:
O agente fora de qualquer sessão, consultável a qualquer momento, com acesso ao histórico de todas as sessões.
_Evitar_: residente, sessão sem objetivo

**Subagente**:
Um trabalhador sem identidade que uma sessão cria para uma tarefa, com perfil e guardrails próprios.
_Evitar_: agente filho

**Agente independente**:
Um subagente sem sessão-pai; é o que avalia o harness sem identidade e sem diário.

## Identidade

**Identidade**:
O que faz um agente ser quem é: o self e o diário. Pertence ao agente e não a uma máquina.
_Evitar_: perfil, persona, plugin identity

**Self**:
O que o agente sabe de si mesmo e de como trabalha com o Pedro; sua parte mais estável.
_Evitar_: `self.md` (o arquivo de hoje)

**Núcleo**:
A parte da identidade que está sempre presente no contexto do agente.

**Diário**:
O registro, por acréscimo, do que o agente viveu; é consultado sob demanda.
_Evitar_: moments (o arquivo de hoje), memória (ambíguo com o histórico)

**Próxima versão**:
Uma mudança no self ou no diário já salva, mas ainda não aplicada. Nunca se perde, nem se a aplicação falhar.

**Evolução do self**:
O processo, separado das sessões, que decide se o self muda.

**Dreaming**:
Um modo de evolução do self, à noite, que faz a curadoria do diário. Fora de escopo por ora.

## Trabalho

**Sessão**:
Um trecho de trabalho de um agente voltado a um objetivo. Pode ser aberta pelo Pedro, pelo agente livre ou por um evento.
_Evitar_: conversa (é o registro, não a unidade de trabalho)

**Objetivo**:
O que uma sessão existe para cumprir. O agente propõe que foi cumprido; quem abriu a sessão confirma.

**Perfil**:
O conjunto de capacidades declarado ao abrir uma sessão.

**Capacidade**:
Uma ferramenta, skill ou subagente que um agente pode usar.

**Catálogo**:
O índice único das capacidades. O perfil filtra o que aparece nele.

**Evento**:
Algo que acorda o agente livre: tempo, mensagem de outro agente, fim de sessão ou algo externo. Os tipos crescem com o tempo.

**Histórico**:
O registro de todas as sessões de todos os agentes, separado da identidade.
_Evitar_: memória, log

## Limites

**Guardrails**:
As definições duras do que um agente pode fazer. São únicos, como os agentes; o Pedro é o gestor e os muda a qualquer momento.
_Evitar_: portão (é só um mecanismo que os impõe)

**Regra de projeto**:
Uma regra de guardrails que vale só para um projeto. Só existe se o Pedro aprovar.

**Aprovação**:
Um pedido que espera a decisão do Pedro: uma ação, uma regra de projeto ou uma capacidade fora do perfil.

## Lugares

**Corpo**:
O runtime que hospeda os agentes.
_Evitar_: harness (é o conceito geral), rig (é só a biblioteca), in_a_diet (nome provisório), casa (o nome afetivo)

**Daemon**:
Um processo do corpo com ciclo de vida próprio. Pode hospedar vários agentes ou um só.

**Proxy**:
Um daemon numa máquina em que o agente não está, usado para dar acesso a essa máquina.

**Migração**:
A ida de um agente de um daemon para outro, sem que ele seja duplicado.
