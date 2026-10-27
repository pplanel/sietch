# 10: Pedidos que passam pelo Pedro

**What to build:** Dois pedidos do agente vão para a fila de aprovações e só valem com o ok do Pedro: usar uma capacidade que está fora do perfil da sessão, e propor uma capacidade nova para o catálogo.

**Blocked by:** 06 (Fila de aprovações), 09 (Catálogo e perfil).

**Status:** ready-for-agent

- [ ] Pedir uma capacidade fora do perfil passa pelos guardrails e, se for o caso, pela fila; aprovada, ela fica disponível só naquela sessão.
- [ ] Propor uma capacidade nova cria um item na fila; aprovada, ela entra no catálogo.
- [ ] Recusado, o agente recebe a recusa.
- [ ] Testes pela interface dos módulos Capacidades e Aprovações.
