# 07: Guardrails únicos e regras de projeto

**What to build:** Os guardrails passam a ser um serviço único, gerido pelo Pedro, com uma réplica em cada daemon para decidir offline. Uma mudança na base vale sem reiniciar o daemon. Uma edição local é mergeada à réplica e vale só para o projeto a que se refere, depois de aprovada pela fila (ADR 0004).

**Blocked by:** 06 (Fila de aprovações).

**Status:** ready-for-agent

- [ ] O serviço único de guardrails, e o daemon sincronizando a sua réplica com ele.
- [ ] Sem acesso ao serviço, o daemon decide pela réplica.
- [ ] Uma mudança na base passa a valer sem reiniciar o daemon.
- [ ] Uma regra de projeto proposta entra na fila e só vale depois que o Pedro aprova.
- [ ] Uma regra de projeto vale só para o projeto a que se refere, mergeada à réplica.
- [ ] Testes do módulo Guardrails cobrindo réplica offline, mudança sem reiniciar e escopo das regras de projeto.
