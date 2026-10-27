# 12: Eventos: tempo e fim de sessão

**What to build:** Um agendamento acorda o agente livre com um contexto novo. Quando uma sessão termina, o agente livre do agente dela é avisado. Um evento também pode abrir uma sessão, e nesse caso é o agente livre quem confirma o fim, podendo escalar para o Pedro. Os eventos agendados ficam guardados no storage de estado.

**Blocked by:** 08 (Sessão com objetivo).

**Status:** ready-for-agent

- [ ] Trait `EventSource`, extensível, com uma fonte de tempo (horário e intervalo).
- [ ] Um evento acorda o agente livre do agente certo, com um contexto novo.
- [ ] O fim de uma sessão dispara o evento "fim de sessão" para o agente livre.
- [ ] Um evento pode abrir uma sessão; o agente livre confirma o fim dela ou escala para o Pedro.
- [ ] Os eventos agendados vivem no storage de estado e sobrevivem a um reinício.
- [ ] Testes do módulo Eventos pela interface.
