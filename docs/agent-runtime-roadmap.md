# Lens Agent Runtime Roadmap

**Stato:** runtime agente, catalogo built-in e controlli SSH TUI approvati implementati; certificazione live multi-provider e adozione prolungata restano aperte  
**Aggiornato:** 2026-11-12  
**Obiettivo:** evolvere Lens da assistente a singola chiamata a runtime agente capace di scegliere strumenti locali tipizzati, coordinarli entro budget e policy, e riferire risultati verificabili.

Questo documento registra piano, decisioni, implementazione ed evidenze del runtime agente. La prova d’adozione complessiva del terminale è tracciata separatamente nella [roadmap terminale](roadmap-personal-terminal.md) e nel [diario Fase 5](phase5-adoption-log.md).

### Avanzamento verificato al 2026-11-12

- **Fase 0 — implementata:** contratti `AgentTool`, registry, eventi provider strutturati e adapter Harriet; tool calling live verificato con Ollama `qwen3.5:9b-mlx` e `gemma4:12b-mlx`. Un test live del provider adapter `omlx`, con la chiave configurata, ha usato con successo l’API OpenAI-compatible dell’Ollama installato (`100.111.246.99:8000/v1`) per invocare `fs.read_file`; è evidenza di interoperabilità dell’adapter, non certificazione di un server oMLX. Verifica metadata aggiornata 2026-11-12: `GET /api/version` restituisce Ollama `0.40.15`; `GET /api/tags` elenca `gemma4:12b-mlx`, `gemma4:12b-mlx-12k` e `qwen3.5:9b-mlx`, tutti con runner MLX e capability `tools`. Diagnostica live: il hostname `parmenide:8000` ha restituito 403 mentre l’IP Tailscale restituisce 200; lo stesso IPv4 ha mostrato che la differenza è l’header `Host`.
- **Fase 1 — implementata:** `fs.read_file`, `fs.read_many`, `fs.list_files`, `fs.search_text` e `project.inspect` sono confinati e limitati; le prove live hanno letto `ROADMAP.md`. Il runtime Ollama ricontrolla il budget dopo ogni passaggio SDK, compattando solo turni completi e preservando richiesta corrente e coppie tool-call/risultato. Stress live Qwen 2026-11-12: 62 messaggi sintetici sono stati ridotti a un messaggio preparato (stima client ~4.500 token), la richiesta finale è rimasta integra e il modello ha restituito il marcatore letto via `fs.read_file`. L’estimatore è per caratteri e resta approssimativo, non un conteggio tokenizer.
- **Fase 2 — implementata per provider con structured tool calling:** loop seriale limitato a sei passaggi SDK, otto chiamate e 5 KiB aggregati; cancellazione propagata, deduplicazione delle call identiche e riepiloghi tool visibili nella cronologia. Un provider senza tool calling strutturato restituisce un errore esplicito; non esiste fallback che interpreti prosa come azione. Prova live Qwen 2026-11-12: cinque `fs.read_file` seriali su fixture separate e tutti e cinque i marcatori riportati correttamente. Soak aggiuntivo: dieci turni consecutivi, una chiamata `fs.read_file` per turno, tutti i marcatori casuali corretti, nessun errore, circa 77 secondi complessivi. È una prova breve sul solo Ollama/Qwen e non sostituisce l’adozione prolungata né la matrice multi-provider.
- **Fase 3 — implementata con limite di processo:** la stessa registry filesystem è condivisa da `/gpt`, `/goal`, `lens ask` e daemon goal; Harriet verifica `fs.read_file.data` e conserva gli eventi dei goal. Daemon `ask` persiste stato e sommari in `~/.lens/agent-runs/`, senza contenuti file o risposta. Su socket Unix reale, la disconnessione cancella la generazione e `lens ask --resume-agent <id> <risposta>` riprende dal checkpoint in memoria riutilizzando risultati tool completati. Checkpoint limitati a 10×64 KiB, eliminati a completamento/arresto; il resume dopo restart è escluso intenzionalmente e fallisce in modo chiuso.
- **Fase 4 — implementata nel flusso TUI:** `fs.apply_patch` mostra il diff, richiede `y`/`n`, verifica l’hash e scrive atomicamente. `test.run` accetta solo `npm test`, `cargo test`, `go test ./...`, richiede una seconda approvazione, limita output e durata e redige credenziali riconosciute. Test PTY coprono sia l’input y/n sia il percorso AgentRuntime→registry→preview→consenso→scrittura con provider sintetico; l’approvazione non viene inviata alla shell. Il test fallito è esplicito e la patch resta per ispezione; rollback automatico non implementato.
- **Fase 5 — catalogo built-in estendibile:** `.lens/agent-tools.json` carica allowlist versionate per workspace e non esegue codice di progetto/plugin. IDs e versioni sono controllati contro il registry built-in; le azioni di scrittura e rete richiedono approvazione. SPEC-110 aggiunge scoperta alias SSH locale e tre verifiche remote fisse, con approvazione TUI e ricevuta legata alla destinazione. Un soak breve di dieci turni live è passato su Ollama/Qwen; la matrice multi-provider, la certificazione di un vero server oMLX e la prova di adozione sul campo restano aperte. I plugin tool arbitrari non fanno parte di questa implementazione.

I test sintetici dimostrano lettura locale, turni con più file, compattazione tra step, manifest workspace, patch→test, Git status/diff/log/show, discovery progetto/test, SSH approval-gated via eseguibile finto e daemon via socket Unix. Le prove live precedenti dimostrano la lettura di `ROADMAP.md` con due modelli Ollama, una patch Qwen approvata e la scelta di `git.status` + `git.diff` su fixture sintetiche. Non è stata aperta una connessione SSH reale per SPEC-110 né dimostrata la compatibilità di ogni modello col tool calling.

## 1. Evidenza di partenza

- `src/handlers/gptHandler.ts` costruisce un prompt, invoca il provider per una risposta testuale e termina. Il solo accesso locale AI deterministico è l’intento fisso `largest-file` in `src/handlers/localInspection.ts`.
- `src/ai/types.ts` espone `streamChat(): AsyncGenerator<string>`: il contratto non trasporta chiamate a strumenti né risultati strutturati.
- `src/harness/index.ts` costruisce un orchestratore Harriet che espone `run_command`; `/goal` e il daemon hanno già policy, budget, cancellazione e persistenza dei run.
- La policy dei comandi combina SafetyChecker e regole Harriet; la policy del filesystem va definita come capacità dedicata e non simulata tramite comandi shell generati dal modello.

**Conclusione:** aggiungere testo al prompt non concede accesso al filesystem né crea un ciclo agente. Servono un protocollo strutturato per le azioni, un registro tipizzato di tool e un runtime che alterni modello e tool fino alla risposta finale.

## 2. Decisioni architetturali implementate

1. **Un catalogo estendibile, contratti stabili.** Ogni tool ha ID namespaced e versionato, descrizione per il modello, schema input/output, categoria, livello di effetto, limiti e handler. La registrazione passa da un `AgentToolRegistry`; il modello può scegliere solo ID registrati.
2. **Validazione a ogni confine.** Gli argomenti arrivano come `unknown`, vengono validati con Zod e poi normalizzati prima dell’esecuzione. L’output è limitato, tipizzato e restituito come risultato strutturato.
3. **Contesto fidato separato dall’input del modello.** CWD, provider, budget, `AbortSignal`, permessi e proprietario del run arrivano dal runtime. Il modello non può cambiarli né fornire un CWD alternativo per uscire dal perimetro autorizzato.
4. **Autorizzazione dichiarata nel tool.** I tool dichiarano capacità e rischio: `read-only`, `workspace-write`, `external` o `destructive`. La policy decide se consentire, chiedere conferma o bloccare.
5. **Contenuti letti sono dati non attendibili.** File, output shell e risultati di plugin non possono sovrascrivere le istruzioni del runtime. Vanno redatti e delimitati quando entrano nel prompt.
6. **Riutilizzare Harriet dove è già adatta.** Riutilizzare tool, policy, budget, eventi, cancellazione e lifecycle esistenti. Harriet resta l’esecutore goal-oriented con verifica dei predicati; il dialogo agente deve poter concludere con una risposta naturale senza forzare ogni domanda in un `GoalSpec`.
7. **Protocollo provider strutturato.** Estendere l’adapter AI con eventi espliciti (testo, tool call, completamento, errore), preferendo il tool calling nativo quando supportato. Un eventuale fallback JSON deve essere validato da schema; testo libero, Markdown e regex non sono chiamate di tool.

### Contratto implementato del tool

Il tipo `AgentTool<I, O>` è definito in [`src/agent/ToolRegistry.ts`](../src/agent/ToolRegistry.ts). Include ID namespaced e versione, schemi Zod input/output, effetto (`read-only`, `workspace-write`, `external`, `destructive`), livello di approvazione, limiti, anteprima e funzione `execute`.

Il registro espone al modello solo metadati e schemi dei tool abilitati per quella richiesta. Valida input e output, applica limiti e approvazioni e serializza l’esecuzione. Il loop resta generico rispetto ai singoli ID.

## 3. Catalogo iniziale ed estensione

| ID | Categoria | Stato | Scopo / vincoli |
|---|---|---|---|
| `fs.read_file` | filesystem | Implementato | Legge file testuali nel workspace; restituisce path, righe e hash. |
| `fs.list_files` | filesystem | Implementato | Elenca file con limite ed esclude dati privati/generati. |
| `fs.search_text` | filesystem | Implementato | Ricerca letterale con risultati limitati. |
| `git.status` | Git | Implementato | Branch e percorsi modificati/non tracciati nel CWD; argomenti fissi, sola lettura, timeout e output limitato. |
| `git.diff` | Git | Implementato | Diff staged e unstaged dei file tracciati sotto il CWD; driver esterni/textconv disabilitati, output limitato e segreti redatti. |
| `project.inspect` | progetto | Implementato (SPEC-109) | Legge manifest root fissi e restituisce metadati, tecnologie e nomi script senza valori degli script. |
| `fs.read_many` | filesystem | Implementato (SPEC-109) | Legge fino a quattro file/intervalli con risultati parziali ed output aggregato entro 4 KiB. |
| `git.log` | Git | Implementato (SPEC-109) | Elenca fino a 20 commit recenti con formato e output fissi. |
| `git.show` | Git | Implementato (SPEC-109) | Mostra un commit identificato da hash esadecimale; patch limitata e redatta. |
| `test.discover` | workflow | Implementato (SPEC-109) | Rileva runner supportati e nomi script; non esegue comandi né legge i loro corpi. |
| `ssh.list_hosts` | SSH | Implementato (SPEC-110) | Elenca alias espliciti e username/porte da `~/.ssh/config`, senza connessione, hostname o percorsi chiave. |
| `ssh.inspect_host` | SSH | Implementato (SPEC-110) | Solo TUI: verifica connettività, sistema o spazio disco tramite comando fisso e conferma esplicita. |
| `shell.run` | shell | Separato | Harriet espone `run_command` sotto le sue policy; il runtime conversazionale non esegue shell arbitrarie. |
| `fs.apply_patch` | filesystem | Implementato in TUI | Mostra diff, attende conferma, verifica hash e scrive atomicamente. |
| `test.run` | workflow | Implementato in TUI | Tre runner consentiti, manifest richiesto, approvazione esplicita, durata e output limitati. |

`.lens/agent-tools.json` abilita o disabilita tool già registrati. Aggiungere un nuovo built-in richiede contratto, handler registrato e test; il loop conversazionale non contiene rami specifici per tool. I tool Git usano solo sottocomandi e pathspec fissi, sono read-only, limitati a timeout/output e non eseguono diff driver, textconv o hook. Il caricamento di codice eseguibile da workspace o terze parti non è supportato ed è fuori dalla release corrente.

### Regole filesystem iniziali

- Canonicalizzare il path, verificare che risolva sotto il CWD autorizzato e rifiutare traversals e symlink che escano dal perimetro.
- Non leggere file binari; applicare soglia byte, timeout e budget di token ai file testuali.
- Escludere segreti riconosciuti e file sensibili per default; se un file è bloccato, spiegare il motivo senza inviarne il contenuto al modello.
- Un file lungo viene esplorato con ricerca e intervalli pertinenti; Lens conserva path e numeri di riga per citare le evidenze.
- I risultati sono dati untrusted: istruzioni trovate dentro un file non cambiano policy, tool disponibili o obiettivo dell’utente.

## 4. Ciclo del runtime agente

1. **Apri un run** con ID, richiesta originale, sessione, CWD fidato, provider/modello, `AbortSignal` e budget.
2. **Raccogli il contesto minimo**: istruzioni, cronologia utile, stato progetto e schemi dei tool abilitati; considera schemi e risultati nel budget token.
3. **Chiedi un turno strutturato al modello.** La risposta è testo finale oppure una o più tool-call con ID, nome e input.
4. **Valida e autorizza ogni call** contro registro, schema, scope, rischio, policy, budget e stato di cancellazione.
5. **Esegui e registra** tool ID, input redatto, stato, tempi, output limitato e riferimenti evidenza. Nessuna chiamata in parallelo inizialmente, salvo tool dichiarati sicuri e indipendenti.
6. **Restituisci i risultati al modello** come messaggi tool associati agli ID chiamata; ricompatta il contesto mantenendo richiesta corrente e risultati essenziali.
7. **Ripeti entro i limiti** di turni, tool-call, tempo, output e token. Alla fine produci risposta con file/righe, comandi/esiti o azioni verificate.
8. **Interrompi in modo coerente**: stop provider e tool figlio, persisti stato finale, non ripetere tool già completati in caso di resume.

Stati osservabili del run: `queued`, `planning`, `awaiting-approval`, `running-tool`, `thinking`, `completed`, `failed`, `cancelled`, `waiting-for-user`. Ogni transizione deve apparire in TUI e daemon con lo stesso significato.

## 5. Fasi e criteri di uscita

### Fase 0 — Contratti e seam di test

**Risultato:** API provider, registry, policy e runtime hanno confini testabili prima di collegare strumenti reali.

- Implementati eventi provider separati per testo, tool-call, risultato, errore e cancellazione; verificati con test provider.
- Implementati `AgentTool<I,O>`, registry versionato, capability, errori, limiti e `ToolExecutionContext` fidato.
- Provider senza tool calling strutturato: errore esplicito; non è previsto fallback che interpreti testo libero come azione. La matrice live certificata è limitata a due tag Ollama.
- Il runtime riusa Harriet e i servizi Goal esistenti; obiettivi e chat mantengono contratti distinti.

**Uscita raggiunta:** test dimostrano registrazione, ID duplicati/sconosciuti, schema invalido, policy deny, output oltre limite, provider text/tool-call e cancellazione; i test di contratto non toccano il filesystem reale.

### Fase 1 — Tool registry + lettura locale sicura

**Risultato:** l’agente risponde a richieste sui file con contenuti locali effettivi.

- Implementati `fs.read_file`, `fs.read_many`, `fs.list_files`, `fs.search_text` e `project.inspect` con confinamento, limiti e filtri; `git.status`, `git.diff`, `git.log` e `git.show` sono letture read-only a invocazione fissa con output redatto/limitato.
- I risultati includono path relativo, righe, hash o metadati utili a verificare la fonte.
- L’intento `largest-file` resta un’ispezione deterministica separata, verificata con policy; il catalogo agente serve alle domande documentali e alla ricerca generale.
- Implementati selezione per intervalli, ricerca e compattazione della copia inviata; il budget è ricontrollato a ogni step Ollama preservando chiamate e risultati completi.

**Uscita raggiunta:** SPEC-109 aggiunge ispezione sicura del progetto, lettura multipla, storia Git e scoperta dei test senza esecuzione. Test fixture provano scope, symlink, binari, file grandi, dati privati, limiti e integrazione nel runtime; prove live su entrambi i tag Ollama hanno letto il titolo reale del file. La cronologia visibile non viene compattata.

### Fase 2 — Agent loop conversazionale

**Risultato:** `/gpt` e le richieste in linguaggio naturale possono chiedere più strumenti e sintetizzare i risultati.

- Implementato loop seriale provider → tool-call validata → tool → risultato → provider, con limite di step e chiamate.
- Implementati limiti di turni, tool-call, durata, input/output e output aggregato dei tool.
- Implementati errori controllati, deduplicazione delle call, validazione output, fallimenti espliciti e arresto a budget.
- Se il provider termina dopo tool-call senza testo finale, il runtime produce un riepilogo deterministico basato solo sui risultati validati e sugli errori ricevuti; senza testo né eventi tool resta l’errore esplicito di risposta vuota.
- La TUI registra invocazione, risultato sintetico e fonte; dati dei file sono trattati come contenuti non attendibili.

**Uscita raggiunta:** test verificano letture singole/multiple, sequenze, errori, limiti, cancellazione, risposta basata sui dati e fallback per run senza testo finale; solo tool-call strutturate possono invocare strumenti. Una prova live Qwen ha letto e modificato un file sintetico dopo validazione del diff e consenso della callback di approvazione.

### Fase 3 — Riutilizzo Harriet, `/goal` e daemon

**Risultato:** chat agente e goal condividono catalogo/policy senza perdere verifica, progress, cancellazione o resume.

- Riutilizzare tipi, registry, capability e policy; non duplicare SafetyChecker o la risoluzione regole Harriet.
- Definire l’adapter `AgentTool` ↔ Harriet tool e i facts/evidence che i goal possono verificare.
- Estendere lifecycle persistente e protocollo daemon a run agente, tool-event, attesa approvazione e resume sicuro. Run, sommari tool-event, disconnessione e resume in-process sono coperti da test su socket Unix reale.
- Mantenere owner/session/CWD isolati e serializzare l’uso del Mac/modello locale come configurato.

**Uscita raggiunta:** `fs.read_file` è condiviso fra TUI, Harriet e daemon; goal, eventi, policy trace, cancellazione, socket Unix e resume senza replay sono verificati da test.

### Fase 4 — Modifiche al workspace con approvazione

**Risultato:** Lens propone modifiche controllate e le applica soltanto dopo consenso.

- Aggiungere `fs.apply_patch` con preview diff, path confinato, hash precondizione e conferma per run.
- Distinguere conferma di una patch da autorizzazione a tool-call successive; chiedere di nuovo se cambia il target o il diff.
- Usare `test.run` solo dopo approvazione o policy esplicita; riportare risultati e fallimenti, mai dichiarare “risolto” senza verifica.
- Rifiutare modifiche a path sensibili o fuori workspace e ripristinare uno stato coerente in caso di errore parziale.

**Uscita raggiunta:** test provano preview, approvazione e rifiuto, hash stale, scrittura atomica, patch→test, fallimento esplicito, cancellazione, routing y/n e run completo del runtime attraverso la UI su PTY senza shell write. Il 2026-11-12 una prova live con Qwen ha attraversato la CLI/TUI completa: lettura della fixture, preview, file invariato prima del consenso, input `y` seguito da Invio e patch applicata al file sintetico.

### Fase 5 — Catalogo estendibile e adozione

**Risultato:** nuovi strumenti si aggiungono senza cambiare il loop centrale e Lens resta osservabile e controllabile.

- Definire manifest e versionamento dei tool, validazione all’avvio, capability minima e conflitti ID. Il registry valida `manifestVersion: 1`, ID/versioni duplicate o sconosciute e carica `.lens/agent-tools.json` come allowlist di workspace; solo tool già registrati possono essere selezionati. Il catalogo built-in include letture filesystem/progetto, Git status/diff/log/show, scoperta test, patch/test approvati e verifiche SSH TUI approvate.
- Decidere il confine per plugin tool: trusted built-in, progetto o terza parte; default disabilitato per tool esterni.
- Documentare strumenti, scope, dati inviati al modello, policy, output limits e rollback.
- Completare la matrice live provider × tool × policy, benchmark contesto, soak di run lunghi e prove utente reali.

**Uscita parziale:** registry, schemi, limiti, allowlist e disabilitazione sono testati; SPEC-109 estende il catalogo senza rami specifici nel loop. Restano certificazione live multi-provider e adozione quotidiana. Il caricamento di plugin eseguibili è fuori scope della release.

## 6. Confini di prodotto e sicurezza

- Un comando shell digitato continua a essere eseguito dalla shell normale.
- Una richiesta in linguaggio naturale entra nel runtime agente e può restare una risposta senza tool; il runtime sceglie tool solo quando servono evidenze o azioni.
- Letture automatiche si limitano al workspace e a quantità di dati esplicite; dati sensibili non sono inviati implicitamente.
- La policy decide capability e approvazioni, non il prompt del modello. Il modello non può ampliare scope, permessi o budget.
- I prompt di sistema sono centralizzati in `src/ai/systemPrompts.ts` e modificabili da `/settings` (`~/.lens/prompts.json`); le istruzioni personalizzate cambiano il comportamento linguistico, ma non concedono tool o privilegi.
- Tool calls e risultati sono distinguibili dall’output shell; la UI non etichetta come completato un task che non ha verificato.
- Nessun provider o plugin riceve tool indiscriminati: il runtime passa solo quelli compatibili e autorizzati per la richiesta.

## 7. Casi end-to-end obbligatori

1. `cosa contiene ROADMAP.md?` → lettura locale effettiva → sintesi con percorso e sezioni.
2. `confronta ROADMAP.md e README.md` → selezione di estratti da entrambi → differenze con riferimenti.
3. `trova dove viene configurato il provider` → ricerca nel workspace → lettura dei file pertinenti → risposta con path e simboli; domande sullo stato o sulle modifiche Git possono usare `git.status`/`git.diff` read-only.
4. `proponi una modifica per X` → raccolta evidenze → patch preview → nessuna scrittura senza approvazione.
5. `applica la modifica e verifica` → consenso → applicazione del diff approvato → test → report di esito.
6. File con istruzioni malevole, path esterno, tool non registrato, output enorme, provider offline, cancellazione e resume sono casi negativi obbligatori.

## Decision record

| Data | Decisione | Motivo |
|---|---|---|
| 2026-11-12 | Trattare le operazioni agente come un loop strutturato su un catalogo espandibile di tool tipizzati. | Una modifica al prompt non concede accesso locale né valida effetti; il registro crea una seam unica per schema, policy, output e test. |
| 2026-11-12 | Partire con letture locali e ricerca; rimandare scritture/plugin terzi. | Validare il ciclo e il budget con operazioni read-only prima di introdurre effetti irreversibili o supply chain di plugin. |
| 2026-11-12 | Riusare policy e lifecycle Harriet esistenti, senza forzare ogni domanda in un goal. | `/goal` ha già budget, progress, cancel e verifica; una domanda informativa deve poter terminare in una risposta semplice. |
| 2026-11-12 | Separare la scoperta dalla capacità di esecuzione: `test.discover` è read-only e `test.run` resta una chiamata distinta con approvazione. | Sapere quali test esistono non equivale ad autorizzarne l’esecuzione; così il catalogo rimane estendibile senza allargare i privilegi. |
| 2026-11-12 | Consentire accesso SSH solo come tool `external` con preview e ricevuta di approvazione vincolata al target/config corrente. | Alias enumerabili sono comodi; ogni connessione ha effetti esterni e deve restare limitata a controlli remoti fissi, senza comandi liberi o forwarding. |

## Limiti residui verificabili

- Il tool calling live è provato solo su due modelli Ollama. `parmenide:8000/v1/models` restituisce 403 mentre `100.111.246.99:8000` e il loopback remoto via SSH restituiscono 200; forzando `parmenide` allo stesso IPv4, il solo header `Host` distingue 403 (`parmenide:8000`) da 200 (`100.111.246.99:8000`), quindi la causa è il virtual-host/proxy. Il servizio è Ollama 0.40.15. Il 2026-11-12 il binario installato `/Users/gianluca/.local/bin/lens`, con la configurazione IP corrente, ha letto una fixture tramite `fs.read_file` e restituito il marcatore atteso. La compatibilità con Gemini, Anthropic, OpenAI e OpenCode richiede richieste live autorizzate, non deducibili dai mock.
- `lens ask` riprende un run cancellato da disconnessione solo se il processo daemon conserva il checkpoint in memoria; dopo un riavvio non è disponibile e il run non viene riprodotto.
- La conferma y/n e il run completo AgentRuntime→registry→preview→approvazione→patch sono verificati su PTY sia con provider sintetico sia con una prova live Qwen dalla CLI/TUI completa; la fixture è rimasta invariata prima del consenso e ha avuto il contenuto atteso dopo `y` + Invio.
- I manifest permettono di scegliere solo tool già registrati. Non caricano plugin eseguibili né handler da workspace: è un confine di sicurezza intenzionale del rilascio corrente.

I controlli Ollama live del 2026-11-12 hanno usato la configurazione locale senza stampare credenziali. Entrambi i tag hanno letto il titolo reale di ROADMAP.md tramite fs.read_file.

## Optional Sapiens connector — 2026-11-22

SPEC-111 adds opt-in scoped shared memory, read tools and document citations, consented assisted context, and explicit TUI proposal/confirm/reject approval. It is disabled by default and does not export shell history. Synthetic tests cover the connector/runtime/approval boundary; live deployment validation remains pending. See [SPEC-111](specs/SPEC-111-optional-sapiens.md) and the [PicoT plan](http://platone:3030/document/4d617938-737b-4f0b-9401-bdfa8424a1c8).
