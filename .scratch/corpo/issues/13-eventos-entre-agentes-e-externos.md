# 13: Eventos: entre agentes e externos

**What to build:** A Liet manda uma mensagem ao Duncan, e ela chega a ele como um evento. Algo de fora, como um webhook ou a mudança de um arquivo, também acorda um agente.

**Blocked by:** 12 (Eventos: tempo e fim de sessão).

**Status:** ready-for-agent

- [ ] Fonte "mensagem entre agentes": um agente envia, e o agente livre do destinatário recebe.
- [ ] Fonte "webhook": um endpoint HTTP autenticado gera um evento para o agente-alvo.
- [ ] Fonte "arquivo": a mudança de um caminho observado gera um evento.
- [ ] Testes de cada fonte pela interface do `EventSource`.
