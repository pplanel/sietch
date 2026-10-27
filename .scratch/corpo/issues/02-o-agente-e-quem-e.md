# 02: O agente é quem é

**What to build:** A consulta diz com qual agente o Pedro quer falar (Liet, Duncan ou Thufir). O daemon pode hospedar os três ou ser iniciado com um só (`corpo --as liet`). O núcleo da identidade vem do storage de identidade, encriptado pela chave do agente, que vem do `SecretStorage`. Cada consulta monta um contexto novo: lista de tools fixa e núcleo no prefixo (ADR 0002, 0006). Uma importação única traz o `self.md` e o `moments.md` de hoje para o storage.

**Blocked by:** 01 (Consulta ao agente livre).

**Status:** ready-for-agent

- [ ] Traits `IdentityStore` e `SecretStorage`, cada uma com um adaptador real e um em memória; a chave nunca fica presa ao hardware do Mac.
- [ ] A consulta escolhe o agente; um daemon iniciado com `--as` só aceita esse agente.
- [ ] O núcleo da identidade vai no prefixo estável, e cada consulta parte de um contexto novo.
- [ ] Sem a chave do agente, o daemon recusa atender esse agente.
- [ ] Importação única de `self.md` e `moments.md` de um Mac para o storage de identidade, encriptados.
- [ ] O agente não lê o diário de outro agente.
- [ ] Testes do módulo Identidade e do Contexto, pela interface de cada um.
