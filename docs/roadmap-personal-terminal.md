# Roadmap: Lens come terminale quotidiano

**Stato:** piano attivo  
**Aggiornato:** 2026-11-12
**Obiettivo:** rendere Lens il terminale quotidiano di Gianluca, conservando zsh come shell effettiva e aggiungendo ai flussi esistenti affidabilità, ricerca e assistenza AI verificabile.

Questa è la fonte di verità per le fasi successive. Non saltare alla fase più visibile lasciando instabile la shell: ogni fase ha prerequisiti e criteri di uscita. Aggiornare lo stato qui quando una fase viene iniziata o conclusa; le issue/spec tecniche restano nei documenti collegati.

## Decisioni di prodotto

- Lens ospita zsh e rispetta ambiente, configurazione, comandi e programmi interattivi dell’utente. Non implementa una shell proprietaria.
- La sicurezza deve essere coerente nei comandi digitati, nei suggerimenti AI, in `/goal`, `/fix` e nel daemon. Un errore di policy o di trasporto deve essere visibile e non deve lanciare comandi in modo implicito.
- Le funzioni AI sono assistive: le proposte di comando sono distinguibili dall’esecuzione, le azioni sono verificabili e l’utente può interrompere il lavoro.
- Le sessioni e la cronologia locali restano la base. Sync cloud e multiutente restano fuori obiettivo.
- tmux, IDE e ulteriori provider remoti non sono prerequisiti per la prima versione adatta all’uso quotidiano; si anticipano solo se i flussi reali lo richiedono.

## Stato e prossimo passo

- **Fase attiva:** 5 — Prova personale e adozione (Fasi 1–4 completate).
- **Direzione agente pianificata:** runtime a tool tipizzati, lettura locale e coordinamento verificabile; piano in [`docs/agent-runtime-roadmap.md`](agent-runtime-roadmap.md). La Fase 5 resta attiva e le sue prove d’adozione non sono dichiarate concluse.
- **Completato in questo ciclo:** configurazione Ollama del Mac mini, budget e compattazione del contesto, policy Harriet nel percorso Lens, directory corrente propagata al daemon, prove live Qwen/Gemma, prova `/goal` con comando verificato; keybinding readline/zsh (`Ctrl+W`, `Ctrl+U`, `Ctrl+K`, `Alt+←/→`), Tab Bar nell'Header con stato `busy` e scorciatoie (`Ctrl+T`, `Alt+1..9`), allineamento tipi `Theme` (`tsc` a 0 errori), completamento Fase 3 (ricostruzione completa timeline `EventLog`/`TraceEvent`, persistenza `lastOutput` e `policyTraces` in `GoalRunStore`, vista Goal Runs in `/tasks`, test di timeout processo figlio).
- **Fase 1 completata:** startup zsh concatenato ai file utente, hook installati con `add-zsh-hook`, parsing OSC resistente a sequenze divise tra blocchi PTY, input CR/LF riconosciuto come invio.
- **Evidenza Fase 1:** test PTY reale con dotfile sintetici che spostano `ZDOTDIR` e azzerano `precmd_functions`; probe PTY non invasivo col `.zshrc` effettivo: exit code nonzero, cambio cwd e `Ctrl+C` osservati. Nessun dotfile utente modificato.
- **Fase 2 completata:** editor prompt con cursore, editing in mezzo, cancellazione e navigazione multilinea; completamento file/directory con sostituzione del token; paste multilinea; recupero cronologia e ripristino sessione; tab isolate con comandi in corso; copia output da sink controllato; spill dell’intero output oltre 500 righe. Le prove TUI hanno confermato editing, completamento, paste, history-up, cambio/chiusura tab e processi indipendenti. La prova clipboard usa l’evento tasto sintetico e un sink finto: non modifica la clipboard reale e non dimostra l’intercettazione del tasto da parte di ogni terminal emulator.
- **Fase 3 completata (2026-11-10):** lifecycle persistente in `~/.lens/goals/` con ID, stato, cwd, progresso, `lastOutput`, `policyTraces` e timeline `EventLog` completa; `/goals [id]`, `lens goals [id]` e `/tasks` li rendono consultabili. TUI e daemon hanno owner separati; al riavvio i run `queued/running` col proprietario terminato diventano `failed` senza ripetere comandi. Le escalation salvano checkpoint serializzabili con facts, GoalSpec, budget, recovery, contatori di loop, contesto di riparazione, eventi `EventLog` e tracce; `/goal --resume <id> <risposta>` e `lens ask --resume <id> <risposta>` riprendono lo stesso ID, ricostruiscono la timeline `EventLog` con ID monotoni, applicano la risposta umana e continuano senza replay del tool già eseguito. Ctrl+C annulla il goal TUI; disconnect daemon raggiunge provider (`ask` e `goal`) e process group; `/quit` e `Ctrl+D` condividono la stessa semantica di uscita pulita. Le fasi 4 e 5 restano intatte.
- **Correzione di sicurezza anticipata dalla Fase 4:** rilevamento comandi usa `execFile` con argomenti separati; input con metacaratteri non viene interpretato da una shell.
- **Verifica corrente (2026-11-11):** Lens 239 test/44 file passati; `tsc --noEmit`, lint, build, `docs:verify` e `git diff --check` passati. Harriet non è stata modificata in Fase 4; l'ultima verifica era build e 379 test/33 file. La verifica policy include shell diretta con conferma, `/goal`, `/fix` e daemon.
- **Prova TUI:** avviata la build dev in PTY interattivo; caratteri inviati singolarmente, freccia sinistra e inserimento nel mezzo hanno eseguito `echo xab` e prodotto `xab`. Questo convalida editing key-by-key e rendering del cursore; non copre ancora cancellazione, completamento, copia/incolla o tab multiple.
- **Fase 4 completata (2026-11-11):** redazione contestuale, gestione privacy/cancellazione, confronto semantico con FTS, snapshot sessione debounced e atomico, isolamento plugin e audit dei percorsi policy sono implementati e verificati. Il dettaglio resta nella sezione Fase 4.

## Fase 1 — Shell e zsh affidabili

**Risultato:** Lens rileva correttamente stato e completamento dei comandi con la normale configurazione zsh dell’utente.

1. Riprodurre un avvio reale con il `.zshrc` effettivo, plugin/framework presenti, directory iniziale reale e terminale interattivo.
2. Verificare se gli hook temporanei di Lens (`precmd_functions`, OSC 9001) sopravvivono alle inizializzazioni dell’utente; verificare l’evento `isBusy` anche quando l’input non termina nel `\r` atteso.
3. Definire l’integrazione con zsh in modo che non richieda di riscrivere il file di configurazione personale. Se serve un hook, installarlo in modo isolato e reversibile e documentare il fallback.
4. Verificare preservazione di cwd, variabili d’ambiente, alias/funzioni, prompt, output ANSI, stdin interattivo, resize e segnali.
5. Aggiungere test automatici per exit code 0/nonzero, comando lento, comando terminato da `Ctrl+C`, input senza carriage return, output multilinea e shell inizializzata da rc utente.

**Criteri di uscita — soddisfatti**

- Nessun blocco di `isBusy`; exit code 1 e 130 osservati dal PTY.
- `Ctrl+C` interrompe il processo attivo e il prompt successivo resta operativo.
- Lens funziona col `.zshrc` reale senza modificarlo; i test sintetici verificano cambio di ZDOTDIR e reset di `precmd_functions`.
- Test automatici coprono OSC 7/9001 divisi tra chunk e integrazione zsh su PTY.

**Riferimenti:** `SPEC-007`, `SPEC-008`, `SPEC-ISSUE-012`.

## Fase 2 — Flussi da terminale quotidiano

**Risultato:** i gesti frequenti non richiedono workaround rispetto al terminale abituale.

**Stato:** completata 2026-11-09.

1. Fare un inventario d’uso realistico: navigazione, editing della riga, correzione nel mezzo del comando, completamento file/directory, incolla multilinea, cronologia, copia output e sessioni multiple.
2. Editor con cursore Unicode, inserimento, Backspace/Delete, frecce, Ctrl+A/E, navigazione verticale multilinea e rendering del cursore; test unitari e prove TUI coprono i casi principali. `Ctrl+Shift+C` resta distinto da `Ctrl+C` nel keymap.
3. Completamento su path relativi, prefissi directory, nomi con spazi e quoting; prova interattiva con file reali e cycling Tab completata. Gli hint seguono il testo corrente.
4. Verificare ricerca e ripristino della cronologia tra sessioni, incluse sessioni con output lunghi.
5. Correggere soltanto gli attriti riprodotti nell’inventario; aggiornare help e README per i comportamenti confermati.

**Criteri di uscita — soddisfatti**

- Input editing, completamento, incolla, copia e navigazione cronologia hanno comportamento prevedibile e coperto da test.
- Le tab preservano cwd e stato atteso; cambio/chiusura tab non interrompono processi appartenenti ad altre tab.
- L’utente può recuperare un comando precedente senza dover cercare manualmente nel database.

**Evidenza aggiunta 2026-11-09:** input key-by-key nel TUI ha verificato inserimento nel mezzo, Backspace, history-up, completamento filesystem e cycling corretto delle directory. Prima della correzione `ls ` accettava il vecchio `/help`; ora hint e modalità seguono il componente sottoscritto all’InputEngine e i candidati vengono applicati alla stessa base. Il paste live di due righe è rimasto nell’editor senza eseguire i comandi. La prova live ha cambiato tab durante `sleep 120`, è tornata alla sessione ancora busy e ha poi chiuso l’altra tab durante `sleep 60`: Lens è rimasto aperto, la shell superstite ha completato ed è tornata al prompt. Test dedicati verificano routing store, controllo `/tab` mentre busy, lifecycle del PTY figlio, selezione output, invocazione del bridge clipboard senza toccare la clipboard reale e ripristino sessioni con limite 1000 voci in una home temporanea. Ctrl+C dal terminale esterno ha terminato Lens e non è una simulazione valida dell’input TUI.

**Verifica conclusiva Fase 2:** un sink finto ha verificato il percorso `Ctrl+Shift+C` → selezione dell’output shell → adapter clipboard senza usare gli appunti di sistema. Un test isolato ha scritto 750 righe in una directory temporanea e verificato che lo spill conservi tutte le righe, incluse le prime 500; il vecchio writer iniziava a salvare solo dalla riga 501. Non è stata fatta una prova con il tasto fisico e l’app clipboard del sistema.

**Riferimenti:** `SPEC-002`, `SPEC-007`, `SPEC-009`, `SPEC-010`; backlog keybinding in `SPEC-ISSUES.md`.

## Fase 3 — Sessioni e lavori lunghi recuperabili

**Risultato:** processi background e goal AI hanno un lifecycle comprensibile e controllabile.

**Stato:** completata 2026-11-10.

1. **Implementato:** stati persistenti per goal `queued`, `running`, `waiting-for-user`, `completed`, `failed`, `cancelled`; file atomici per ID con owner/PID, progress e risultato sintetico. Ispezione da `/goals [executionId]`, `lens goals [executionId]` e `/tasks`.
2. **Implementato:** Ctrl+C nel TUI annulla il goal della sessione; chiudere la tab o uscire dal TUI (`/quit` o `Ctrl+D`) annulla i run posseduti e ferma i task in background conservando log e record su disco; la chiusura socket o shutdown del daemon annulla sia `goal` sia `ask`. `AbortSignal` interrompe la richiesta provider e `run_command`; su POSIX Lens termina l’intero process group.
3. **Implementato:** presentare l’escalation, persistere checkpoint e intento, acquisire una risposta tramite CLI o TUI e riprendere lo stesso execution ID. Il checkpoint ricompila le closure dei predicati, conserva i facts, il budget residuo e la timeline `EventLog`/`TraceEvent`, e applica la risposta come `USER_RESPONSE`; una prova con file sintetico conferma che un tool già completato non viene ripetuto.
4. **Implementato:** al riavvio i run queued/running con PID terminato diventano `failed`, separando owner TUI/daemon e preservando processi ancora vivi; il riavvio non riesegue comandi. I checkpoint `waiting-for-user` sopravvivono al riavvio e ricostruiscono la timeline `EventLog` completa al resume.
5. **Implementato:** ID, cwd, progress, exit code, tool finale, `lastOutput`, `policyTraces`, timeline `events` e goal soddisfatti sono salvati nel record e consultabili da CLI e TUI.
6. **Implementato:** un solo goal daemon attivo, Ollama serializzato, timeout con terminazione dell'albero di processi POSIX e verifica testata.

**Criteri di uscita — soddisfatti**

- L’utente può interrompere un goal e confermare che processo e richiesta modello cessano.
- Un’escalation richiede input umano e riprende dallo stato persistito; restart non duplica un comando già eseguito.
- Processi e output sopravvivono alla chiusura del TUI secondo una semantica documentata.
- Test coprono cancel, resume, timeout, restart e processo figlio terminato.

**Riferimenti:** `SPEC-012`, `SPEC-106`.

## Fase 4 — Cronologia sicura, ricerca e robustezza

**Risultato:** Lens conserva dati utili, cerca risultati pertinenti e contiene i guasti interni.

**Stato:** completata 2026-11-11.

1. **Completato (2026-11-11):** sostituire il filtro per parole generiche con redazione contestuale di assegnazioni, opzioni nominate, header di autenticazione/API key, URL con credenziali e blocchi PEM; mantenere consultabili comandi innocui come `ssh-keygen` e `keyword`. Redazione applicata a JSONL, SQLite, memory entries, embeddings, prompt di fix e session recovery.
2. **Completato (2026-11-11):** documentati i campi persistiti; file/dir privati (`0600`/`0700`); spazio iniziale omette il comando dall'archivio Lens; `/history clear confirm` rimuove DB/FTS, error memories, JSONL e history sessione. Goal lifecycle e shell-native history sono esplicitamente separati.
3. **Completato (2026-11-11):** `/history` usa gli embedding salvati; verificato con vettori sintetici che recupera `git branch --show-current` per una query semanticamente correlata che non ottiene match da FTS. Il finding SPEC-ISSUE-008 era obsoleto.
4. **Completato (2026-11-11):** aggiornamenti ravvicinati dello snapshot vengono accorpati per 250 ms; rename atomico e permessi verificati, round-trip di recovery testato.
5. **Completato (2026-11-11):** eccezioni hook vengono registrate e il singolo hook viene disabilitato; gli altri plugin proseguono. L'hook safety fallisce chiuso.
6. **Completato (2026-11-11):** i test confermano shell diretta con richiesta di conferma, blocco policy prima dell'esecuzione in `/goal` e `/fix`, regole progetto applicate al cwd della richiesta nel daemon, tracce policy consultabili e suggerimenti AI sottoposti allo stesso percorso shell prima dell'esecuzione.

**Criteri di uscita**

- I comandi innocui che contengono parole ambigue restano ricercabili; i segreti coperti dai casi di test non vengono persistiti in chiaro.
- La ricerca restituisce risultati semanticamente utili oppure Lens non calcola più embedding non utilizzati.
- Arresto anomalo durante il salvataggio non perde l’intera sessione né la corrompe.
- Errori dei plugin non interrompono la pipeline del comando.
- Le decisioni di policy sono visibili e nessun percorso esegue un comando bloccato.

**Riferimenti:** `SPEC-009`, `SPEC-010`, `SPEC-011`; `SPEC-ISSUE-008/010/011/013`.

## Fase 5 — Prova personale e adozione

**Risultato:** evidenza d’uso reale sufficiente per decidere se Lens può sostituire il terminale precedente.

**Stato:** avviata 2026-11-11. La prima sessione copre avvio, recupero, `pwd`, processo breve, uscita pulita e una richiesta `/gpt` riuscita via Ollama dopo aver attivato il tunnel SSH. Il feedback d’uso ha portato a una risposta misurata per la domanda sul file più grande, con comando fisso e policy check; un secondo feedback ha corretto il viewport che poteva nascondere il prompt dopo output lungo; ora le domande e risposte AI hanno un trattamento visivo distinto senza decorare i comandi shell. Il 2026-11-14 è stato aggiunto il passaggio interattivo del PTY per sessioni SSH in primo piano; copre input, sequenze ANSI e ritorno al prompt sui marker shell, con verifica sintetica. Mancano scenari di lavoro quotidiano e osservazione nel tempo; il registro è in [`docs/phase5-adoption-log.md`](phase5-adoption-log.md).

1. Usare Lens come terminale principale per un ciclo concordato di lavoro reale, includendo progetti, Git, comandi interattivi, processi lunghi e riavvii.
2. Annotare ogni ricorso al terminale precedente con scenario e causa; separare bug, funzione mancante e preferenza personale.
3. Risolvere i blocchi d’uso; classificare il resto come backlog esplicito senza allargare la release.
4. Fare un controllo finale di installazione/upgrade, configurazione Ollama/oMLX, dati persistenti, aiuto comandi e documentazione.
5. Dichiarare Lens terminale quotidiano solo se i criteri delle fasi 1–4 restano veri nella prova reale; non basta una build o una demo.

**Criteri di uscita**

- Nessun blocco di shell o perdita di sessione nella prova; ogni regressione trovata è chiusa o accettata esplicitamente come backlog.
- Configurazione ripristinabile e manuale sufficiente per reinstallare senza dipendere da questa conversazione.
- README, specifiche e stato implementativo descrivono il comportamento realmente verificato.

## Backlog successivo, fuori dal percorso minimo

- Rilevamento tmux/pane e integrazione con multiplexer.
- Miglior supporto a sessioni SSH/remoti e profili di host.
- Sincronizzazione tra dispositivi o multiutente (attualmente fuori obiettivo).
- Distribuzione, auto-update e release semplificati, dopo aver stabilizzato l’uso locale.

Non iniziare questi elementi per anticipazione: inserirli nel percorso principale solo quando la prova d’uso mostra che impediscono l’adozione.

## Regole di avanzamento

- Una fase si chiude solo quando i suoi criteri sono dimostrati con test o prova d’uso adeguata e la documentazione è aggiornata.
- A inizio di ogni successivo lavoro su Lens, leggere questa roadmap e ripartire dal primo criterio incompleto. Conservare esplicitamente tutte le fasi successive.
- Prima di modificare, controllare il worktree e preservare le modifiche locali esistenti.
- Niente commit, push o merge senza richiesta esplicita.
- Al completamento di una fase aggiornare `Stato e prossimo passo`, i riferimenti SPEC e la sezione Implementation Status di `AGENTS.md`.
