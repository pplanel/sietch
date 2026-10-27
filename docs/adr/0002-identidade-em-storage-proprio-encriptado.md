# A identidade fica em storage próprio, encriptada pela chave do agente

A identidade (self e diário) deixa de ser `self.md` e `moments.md` locais, presos ao Mac. Ela passa a morar numa camada de storage própria, separada do histórico das sessões e encriptada pela chave do agente. A chave vem de um `SecretStorage` (1Password, KMS…) e nunca é vinculada ao hardware de um Mac. Isso deixa um agente rodar em qualquer máquina sem copiar a identidade. O acesso à identidade é por MCP ou tool, assíncrono e, se possível, fora do contexto da sessão.

## Considered Options

- Uma camada única para histórico e identidade: recusada, porque as duas têm confidencialidade e ciclo de vida diferentes.
- Keychain do Mac: recusado, porque prende a identidade ao hardware.
