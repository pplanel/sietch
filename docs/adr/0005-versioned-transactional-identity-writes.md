# Identity writes are versioned and transactional

Every change to the self or the diary first goes to a buffer and is saved as the next version. Only then is it applied, by transaction. If applying fails, there is a rollback, the next version stays saved and the case becomes an operational error. The self can never be corrupted, the evolutionary history can never be lost (there is always a rollback), and neither can the next version. Self evolution is a process separate from sessions (for example, dreaming); its design is out of scope for now.
