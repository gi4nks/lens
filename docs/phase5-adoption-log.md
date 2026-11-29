# Registro prova personale — Fase 5

Obiettivo: raccogliere evidenza durante l’uso quotidiano di Lens e annotare ogni ricorso al terminale precedente, senza confondere bug, funzioni mancanti e preferenze.

La fase resta aperta finché il ciclo di lavoro reale non copre i criteri della roadmap. Non registrare segreti, contenuti privati o output sensibili; usare descrizioni brevi e ID di issue quando serve.

## Sessioni

### Follow-up 2026-11-11 — marcatori simbolici per gli scambi AI

- **Feedback sulle prove precedenti:** le bande sature a tutta larghezza appesantivano la CLI; `LENS` si saldava alla risposta; `TU` sembrava un’etichetta da chat e il box verde si estendeva per l’altezza del testo.
- **Nuova proposta implementata:** la domanda AI ora usa la stessa riga del comando shell digitato (timestamp inline, testo blu in grassetto, fondo normale); risposta AI e output shell condividono una fascia grigio scuro (`#252525`), con `↳` verde per la risposta. Nessuna etichetta; renderer specifici `ls`/`git` preservati.
- **Verifica:** 14 test UI mirati, type-check e build passati. La resa è coperta da test Ink per contenuti e bordo; serve il riscontro visivo manuale nella TUI reale.

### Follow-up 2026-11-11 — sfondo output shell

- **Richiesta:** estendere il trattamento grafico agli output dei comandi non AI.
- **Implementazione:** l’output shell viene reso su una fascia grigio scuro (`#252525`); timestamp, comando digitato e renderer specifici (ls/git) conservano il trattamento attuale.
- **Verifica:** 14 test UI mirati, type-check, lint, build, `docs:verify` e `git diff --check` passati. La suite verifica il layout di history e che gli output `ls`/`git` continuino a passare dai renderer esistenti; la resa del fondo va confermata visivamente nella TUI reale.

### Follow-up 2026-11-12 — richiesta AI allineata al comando shell

- **Richiesta:** mostrare il timestamp e la richiesta AI sulla stessa riga del simbolo, come `timestamp ❯ comando` per i comandi shell.
- **Implementazione:** timestamp inline seguito da `✦` e richiesta in blu grassetto; la riga della risposta resta sul fondo grigio già condiviso con l’output shell.
- **Verifica:** 15 test UI mirati, type-check, lint, build, `docs:verify` e `git diff --check` passati.

### Follow-up 2026-11-11 — prompt mantenuto visibile dopo output lungo

- **Feedback:** dopo la risposta corretta sul file più grande, il prompt sembrava sparire e l’utente non riusciva a impartire altri comandi.
- **Causa e correzione:** il viewport stimava le righe della cronologia contando solo gli a capo; il wrapping per larghezza del terminale faceva eccedere il contenuto e sottraeva spazio all’input. Ora il budget considera la larghezza visuale delle righe e conserva spazio per il prompt.
- **Verifica:** regressione mirata con cronologia sintetica stretta/larga; suite completa 239 test/44 file, type-check, lint, build, `docs:verify` e `git diff --check` passati.
- **Adozione:** da riconfermare nella TUI installata dopo un output AI lungo; la suite verifica il calcolo del viewport, non l’interazione manuale nel terminal emulator.

### Follow-up 2026-11-11 — risposta misurata sul filesystem

- **Feedback:** una domanda sul file più grande spiegava possibili comandi ma non ispezionava il CWD; il modello proponeva inoltre opzioni GNU non portabili su macOS.
- **Correzione:** l’intento riconosciuto esegue un unico `find`/`stat` fisso e platform-native, controllato da SafetyChecker e Harriet, quindi mostra comando, output e file misurato. I blocchi Markdown nelle risposte AI non vengono più interpretati come piani.
- **Verifica al primo fix:** 238 test su 43 file passati. La suite completa dopo la correzione del prompt è a 239 test su 44 file; type-check, lint, build, `docs:verify` e `git diff --check` passati. I test con directory e file sintetici verificano dimensione, path con spazi, policy e risultato reso nella history.
- **Ancora da provare nell’adozione:** chiedere la stessa cosa nella TUI installata sul CWD di lavoro e verificare che il risultato sia utile con un repository grande; la ricerca include discendenti nascosti e non segue i symlink.

### 2026-11-11 — smoke iniziale dal worktree

- **Avvio:** `npm run dev`, Lens v2.0.0, nel worktree `lens`; prompt zsh dell’utente caricato e modello mostrato in footer `qwen3.5:9b-mlx`.
- **Installazione:** `lens --version` restituisce `2.0.0`; `/Users/gianluca/.local/bin/lens` punta al `dist/cli.js` di questo worktree. Nessuna reinstallazione globale necessaria per la prova corrente.
- **Verificato:** Lens è partito e ha ripristinato una sessione; `pwd` ha restituito `/Users/gianluca/Projects/github/gi4nks/lens`, `sleep 1` è apparso come processo attivo e il prompt è tornato disponibile. `Ctrl+D` ha terminato Lens con exit code 0.
- **Rete e AI:** Tailscale rende Parmenide raggiungibile, ma Ollama ascolta solo sul loopback del Mac mini. Le GET SSH-forwarded a `/api/version` e `/api/tags` hanno risposto (Ollama 0.40.15; tag Qwen e Gemma presenti). Ho aperto il tunnel locale sulla porta 8000 e salvato `ollamaUrl=http://127.0.0.1:8000` tramite `/ollama`. La chiamata diretta sintetica ha risposto `LENS_OK`; dopo il riavvio di Lens, `/gpt What is 2 + 2? Reply only with the number.` ha restituito `4`.
- **Osservazioni da ricontrollare:** prima del tunnel l’AI andava in timeout sull’URL `parmenide:8000`; nella stessa sessione, subito dopo aver cambiato URL, una richiesta è rimasta in attesa. Dopo il riavvio Lens ha usato la configurazione salvata e la richiesta è riuscita. Il ripristino mostrava due messaggi di stato ravvicinati e un vecchio `Unknown command: /session`; monitorare in sessioni successive, senza considerarli regressioni confermate.
- **Non coperto:** sessione di lavoro reale prolungata, Git operativo, comandi interattivi, cambio tab durante un processo, SSH interattivo, riavvio con lavoro da recuperare, installazione/upgrade.
- **Esito:** nessun blocco nel percorso breve; insufficiente per dichiarare completata la prova d’adozione.

### Recheck 2026-11-12 — installazione locale

- `lens --version` restituisce `2.0.0`; `lens --help` elenca `ask`, `goals` e `agent-runs`.
- `/Users/gianluca/.local/bin/lens` risolve al `dist/cli.js` del checkout Lens attuale. Il bundle installato e `dist/cli.js` hanno lo stesso SHA-256 (`6ed9d90a8279a9683ad178c90e437ae23843c65e1104bc93c7ba4059bd8b2894`).
- Con HOME e workspace sintetici, il binario installato ha eseguito `/gpt`, invocato `fs.read_file` contro `http://100.111.246.99:8000` e restituito il marcatore atteso; test live riuscito con `qwen3.5:9b-mlx`.
- Stress live del budget: 62 messaggi sintetici → primo payload preparato stimato ~4.500 token; richiesta finale conservata e marcatore file restituito. Stima client approssimativa.
- Run live multi-step Qwen: cinque letture `fs.read_file` seriali su file sintetici, tutti i marcatori esatti restituiti; prova breve, non soak prolungato.
- Soak live sequenziale Qwen: dieci richieste agent consecutive su `qwen3.5:9b-mlx` via Ollama `http://100.111.246.99:8000`; una vera chiamata `fs.read_file` per turno su fixture temporanee con marcatori casuali, 10/10 corrispondenze, nessun errore, circa 77 secondi totali. Le richieste non erano parallele e la fixture è stata rimossa a fine prova. Copre un soak breve su un solo provider/modello, non l’uso quotidiano o la compatibilità oMLX.
- **Persistenza:** suite completa 293/293 passata, incluse regressioni per LensDB, session recovery, goal e daemon agent-run persistence.
- **Esito:** installazione, configurazione Ollama, persistenza coperta dai test e documentazione CLI ricontrollate; percorso AI reale verificato. Non sostituisce l’adozione quotidiana.

## Diario da aggiornare durante l’uso

Per ogni attrito, aggiungere una riga con data, scenario, risultato, eventuale fallback e classificazione. Non salvare comandi con credenziali o output privato.

| Data | Scenario | Risultato / attrito | Fallback usato | Tipo | Evidenza o issue |
|---|---|---|---|---|---|
| — | Nessun altro caso ancora registrato | — | — | — | — |

Tipi: `bug`, `funzione mancante`, `preferenza`, `nessun problema`.

## Copertura richiesta prima della chiusura

- [ ] Progetti diversi e navigazione tra directory.
- [ ] Git quotidiano, inclusi diff, branch e operazioni di lavoro normali.
- [ ] Comando interattivo usato davvero nel flusso di lavoro.
- [ ] Processo lungo con cambio tab o attività concorrente; osservare busy, output e ritorno al prompt.
- [ ] Uscita/riavvio e recupero di una sessione utile, senza replay dei comandi.
- [x] Smoke AI locale con modello configurato e risultato visibile (`/gpt`, risposta `4`); resta da provare nel normale flusso di lavoro.
- [ ] Registrati tutti i fallback al terminale precedente, oppure nessuno osservato nel periodo concordato.
- [x] Installazione/configurazione, persistenza, help e documentazione ricontrollati il 2026-11-12 (bundle installato confrontato con `dist/cli.js`; suite 293/293; Ollama raggiungibile e usato live dal binario installato).
