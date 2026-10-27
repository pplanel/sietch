# 14: Proxy

**What to build:** Um segundo daemon, rodando com o papel de proxy, dá acesso ao sistema local da sua máquina. Uma sessão no principal executa um comando ou mexe num arquivo de um projeto dessa outra máquina pelo proxy. Os guardrails são checados no principal, antes do despacho. O proxy também expõe aos agentes os processos e terminais locais (tmux, um servidor de dev).

**Blocked by:** 04 (Ferramentas base sob guardrails), 08 (Sessão com objetivo).

**Status:** ready-for-agent

- [ ] gRPC entre daemons, autenticado pelo trait `Auth`.
- [ ] Um daemon no papel de proxy atende comandos e operações de arquivo da sua máquina.
- [ ] Uma tool da sessão roda na máquina do projeto, pelo proxy.
- [ ] Os guardrails são checados no principal, com as regras do projeto da sessão; uma ação negada nunca chega ao proxy.
- [ ] Processos e terminais locais listados e operáveis pelo agente através do proxy.
- [ ] Testes do módulo Ferramentas (despacho ao proxy) e do proxy pela interface.
