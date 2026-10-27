# 06: Fila de aprovações

**What to build:** Quando os guardrails respondem "perguntar", a ação fica esperando numa fila de aprovações guardada no storage de estado. O Pedro é avisado por notificação e responde por HTTP, de qualquer cliente. Enquanto isso, o agente pode continuar trabalhando em outra coisa.

**Blocked by:** 04 (Ferramentas base sob guardrails), 05 (Storage de estado do runtime).

**Status:** ready-for-agent

- [ ] Uma ação "perguntar" entra na fila e não roda até a decisão.
- [ ] A fila vive no storage de estado e sobrevive a um reinício.
- [ ] Trait `Notifier`, com um adaptador de terminal e um em memória; o Pedro é avisado ao entrar um item.
- [ ] Listar e responder aprovações por HTTP; sim executa a ação, não devolve a recusa ao agente.
- [ ] Enquanto a ação espera, o agente pode seguir com outra coisa.
- [ ] Testes do módulo Aprovações pela interface.
