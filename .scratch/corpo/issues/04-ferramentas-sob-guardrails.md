# 04: Ferramentas base sob guardrails

**What to build:** O agente livre usa as tools base (read, write, edit, search, list, shell). O módulo Guardrails decide cada ação em código, contra uma base local, antes de a tool rodar. Uma ação negada volta ao agente como uma recusa clara. Os ganchos de middleware antes e depois de turno e de tool são o ponto em que Guardrails e Observabilidade se encaixam.

**Blocked by:** 01 (Consulta ao agente livre).

**Status:** ready-for-agent

- [ ] Tools base disponíveis na lista fixa de tools.
- [ ] Trait `Hook` com ganchos antes e depois de turno e de tool.
- [ ] O módulo Guardrails decide sim, não ou perguntar para cada ação, contra uma base local (o serviço único chega no 07).
- [ ] Uma ação negada nunca roda, e o agente recebe a recusa.
- [ ] "Perguntar", até a fila existir (06), é tratado como negação.
- [ ] Testes do módulo Guardrails e do módulo Ferramentas, pela interface de cada um.
