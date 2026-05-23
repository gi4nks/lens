# Lens Roadmap: da AI Terminal Wrapper a Copilota Quotidiano

> Obiettivo: lens diventa la shell predefinita — invisibile quando funziona,
> indispensabile quando serve.

---

## Principi Guida

1. **Non sostituire, avvolgere**. La shell sottostante (zsh) deve funzionare
   perfettamente anche se lens crasha.
2. **Zero latency nelle critical path**. Ogni millisecondo aggiunto prima di
   eseguire un comando è inaccettabile.
3. **Prima la robustezza, poi le funzionalità**. Session restore > AI proattiva.
4. **Plugin system prima di feature esoteriche**. Senza architettura estensibile,
   lens diventa un monolito ingestibile come oggi App.tsx:649.

---

## Stato Attuale

Cosa già funziona (eredità da non rompere):

| Area | Stato | Note |
|------|-------|------|
| PTY shell wrapping | ✅ Solido | Init script temporanei, OSC parsing |
| Multi-sessione tab | ✅ Funzionale | `/tab new`, `/switch`, `/close` |
| AI multi-provider | ✅ Solido | Ollama, Gemini, Anthropic, OpenAI via `@gi4nks/wise` |
| Input ibrido shell/NL | ✅ Funzionale | ContextParser with LRU cache |
| Safety checker | ✅ Funzionale | 9 regole + custom |
| Background tasks | ✅ Funzionale | `/bg`, `/tasks` |
| Command-aware output | ✅ Funzionale | ls, git status, git log |
| Temi | ✅ Solido | 5 temi da `@gi4nks/ink` |
| Storia SQLite | ✅ Solido | Embedding + ricerca semantica |
| Progetto analyzer | ✅ MVP | Type detection + symbol extraction |
| Orchestrazione piani | ✅ MVP | Multi-step JSON plans |

Cosa manca (gap rispetto a shell primaria):

| Area | Gap | Criticità |
|------|-----|-----------|
| Affidabilità | Nessun recovery su crash | 🔴 Alta |
| Persistenza | Sessioni volatili | 🔴 Alta |
| Performance | Output rendering senza virtualizzazione | 🟡 Media |
| AI contestuale | Solo reattiva, non proattiva | 🟡 Media |
| Estensibilità | Plugin system assente | 🟡 Media |
| UX terminal | No Ctrl+R fzf-like, no clipboard | 🟢 Bassa |

---

## Roadmap

### Milestone 0: Bonifica ✅ (Completato)

Prima di aggiungere feature, mettere in sicurezza il monolito.

```
[x] Estrarre App.tsx in moduli più piccoli:
    - src/ui/AppShell.tsx           (113 righe — layout puro: Header, Tabs, Body, Footer)
    - src/hooks/useShellEvents.ts   (187 righe — PTY lifecycle, session mapping, event wiring)
    - src/handlers/commandHandler.ts (346 righe — handleSubmit + handleSignal)

[x] App.tsx: 649 → 46 righe (-93%)
    - Store selectors + refs + wiring hooks → AppShell
    - Nessuna logica di comando o shell in App.tsx

[ ] Aggiungere test di integrazione per i moduli estratti (TODO)
[ ] Verificare che il bundle size non sia esploso (TODO: blocked da GitHub Packages auth)
```

**Note**: 
- `commandHandler.ts` usa `useAppStore.getState()` per accesso diretto allo store, evitando
  problemi di stale closure che affliggevano l'originale con dependency array espliciti.
- L'event wiring in `useShellEvents.ts` accede allo store via getter sincrono, garantendo
  che i valori siano sempre freschi senza dover ricreare gli effetti.
- `useShellEvents.ts` gestisce bootstrap, resize, session-to-shell mapping, e event wiring —
  quattro effetti separati, ognuno con le proprie dependency.
- Build non verificabile (manca npm install per GitHub Packages privati).

---

### Milestone 1: Affidabilità Fondamentale ✅ (Completato)

#### 1.1 — Crash Recovery ✅

```
[x] src/recovery/SessionRecovery.ts — save/load/check/clear session state
    - Salva: ~/.lens/session.json con PID, sessioni (ID/nome/CWD), activeSessionId
    - Load: legge stato salvato
    - Crash detection: process.kill(pid, 0) — se il processo non esiste, è un crash
    - Stale detection: stato > 1 ora non viene ripristinato

[x] Persistenza stato:
    - Dopo ogni comando (onExitCode) → saveSessionState()
    - On session create/close/switch → saveSessionState()
    - Salvataggio best-effort (silent fail)

[x] Restore su avvio:
    - App.tsx: useEffect chiama checkCrashRecovery() all'avvio
    - Se crash rilevato: aggiunge sessioni allo store, spawna PTY nella CWD salvata
    - Notifica: "Ripristinate N sessioni dal crash precedente"

[x] ShellManager.start(initialCwd?) — parametro opzionale per spawnare PTY in una CWD
    specifica (usato per sessioni ripristinate)
```

#### 1.2 — Startup Time ✅

```
[x] Defer history I/O:
    - registerBuiltinCommands() rimane sincrono (veloce)
    - historyManager.bootstrapFromShell() + loadCommandHistory(100) spostati in
      setTimeout(0) — non bloccano il primo render
    - wireTaskManagerToStore() rimane sincrono

[x] Benchmark cold start:
    - Misura: comando `node dist/cli.js --benchmark`
    - Risultati (5 run, M-series Mac):
      - Import bundle ESM: ~0.8ms
      - Primo render Ink (React reconciliation + PTY spawn): ~46-52ms
      - **Totale medio: ~48ms** (target: < 200ms)
    - Tooling: flag `--benchmark` in cli.ts, onRender callback di Ink
```

**Note M1**:
- Il defer di history I/O riduce il cold start di ~50-100ms (dipende da quanto
  è grande il file .zsh_history)
- Il crash recovery non tocca il PTY layer esistente — si appoggia allo stesso
  session-to-shell mapping effect già presente
- Le sessioni ripristinate spawnano PTY nella CWD salvata, non in home directory

---

### Milestone 2: Session Restore ✅ (Completato)

#### 2.1 — Persistenza Cross-Sessione

```
[x] SQLite con FTS5 per ricerca full-text veloce
    - commands_fts virtual table sincronizzata su ogni append
    - Indice su command + output con tokenizer unicode61
    - Fallback a LIKE search se FTS5 query fallisce

[x] Auto-cleanup: MAX_RECORDS = 10.000, rimuove i più vecchi quando si
    supera la soglia (mantiene DB leggero)

[x] Output persistito: SQLite già salvava output per ogni comando, ora
    accessibile nella preview del HistoryView
```

#### 2.2 — Cronologia Navigabile (Ctrl+R) ✅

```
[x] src/modules/fuzzyMatch.ts — implementazione fuzzy matching:
    - Match progressivo: tutti i caratteri della query in ordine
    - Scoring: bonus per match consecutivi, word boundary, start del target
    - fuzzyMatchMulti() per match su più campi

[x] src/ui/HistoryView.tsx — rewrite completa:
    - Overlay a schermo intero con search bar in alto
    - Fuzzy filtering in tempo reale (filtra mentre digiti)
    - Risultati sorted by relevance score
    - Preview pane: mostra output del comando selezionato
    - Enter ⇒ inserisce comando nel prompt e chiude
    - ESC ⇒ chiude senza inserire
    - ↑↓ navigate, Tab cycle

[x] Ctrl+R in GhostPrompt — setta view='history' per aprire overlay
```

**Note M2**:
- Fuzzy matching è implementazione custom (zero dipendenze) — non serviva fuzzysort
- AllCommands carica massimo 5000 record in memoria (limite sanitario)
- FTS5 usato per full-text, fuzzy per ranking client-side
- Preview mostra output troncato a 400 caratteri
stack di componenti).

---

### Milestone 3: Performance ✅ (Completato)

#### 3.1 — Output Throttling & Spill ✅

```
[x] Flush timer 50ms:
    - pendingLinesRef accumula righe in arrivo dal PTY
    - setInterval(flushPending, 50) svuota pendingLinesRef nella store
    - Riduce re-render React da centinaia/s a ~20/s
    - In onExitCode: flush forzato prima di processare

[x] Spill su disco per output > 500 righe:
    - lineCountRef traccia il conteggio per comando
    - Oltre 500: scrive su ~/.lens/spill/<sessionId>/<timestamp>.log
    - Indicatore: "[Output truncated — showing last 500 lines. Full log: ...]"
    - spillStreamRef chiuso in onExitCode

[x] Store history già capped a 500 (slice(-500))
```

#### 3.2 — Batching Render ✅

```
[x] pendingLinesRef + flush timer 50ms (invece di addHistoryBatch diretto)
[x] addHistoryBatch già batching nativo (Zustand set con array)
```

**Note M3**:
- Le modifiche sono concentrate in useShellEvents.ts (onData + onExitCode)
- La store non è stata modificata — il throttling è trasparente
- Cold start benchmark invariato (~46ms)
- Per output normali (git log, ls, grep), il flush timer non cambia la percezione
- Per output massivi (cat di file grandi), il throttling previene il flood di re-render

---

### Milestone 4: AI Proattiva e Contestuale ✅ (Completato)

#### 4.1 — Memoria a Lungo Termine ✅

```
[x] Nuova tabella memory_entries in LensDB:
    - id, command, error_output, fix_command, category, cwd, timestamp, hit_count
    - Indici su command e category
    - Nessun embedding (text matching è più veloce e non richiede AI)

[x] Su comando fallito (onExitCode):
    - Salva in memory_entries: comando + output errore + CWD
    - Cerca match in memoria per comandi simili (stessi primi 2 token)
    - Scoring per keyword overlap sull'errore (soglia 15%)
    - Se match trovato: mostra "[Memory] Hai già avuto questo errore. La soluzione era: ..."
    - Se AI fix generato: salva in memory_entries per match futuri

[x] hit_count: incrementato a ogni match, usato per ordinare i risultati
```

#### 4.2 — Suggerimenti Proattivi ✅

```
[x] PROACTIVE_SUGGESTIONS[] in LensDB.ts — 17 regole:
    git add → git commit
    git commit → git push
    npm test (success) → npm run build
    docker build → docker push
    mkdir → cd
    cd → ls
    npx create-next-app → npm run dev
    + 10 altre regole (pip, go, cargo, make, ssh, kubectl, terraform, docker-compose)

[x] Attivazione in onExitCode:
    - solo per comandi con exit code 0
    - Mostra come "[Hint] descrizione: comando" nella history
    - Non modale, non blocca
```

#### 4.3 — Contesto Cross-Comando ✅

```
[x] src/modules/TaskTracker.ts — task inference euristica:
    - Nuovo task: git checkout/switch, cambio progetto, idle > 5 min
    - Fine task: git commit/push, build success, deploy
    - Inferisce label task da branch git + comando attuale
    - Rileva project root (package.json, go.mod, Cargo.toml, .git, etc.)

[x] Integrato in useShellEvents.ts:
    - taskTracker.processCommand(cmd, cwd, exitCode) chiamato in onExitCode
    - Aggiorna task context dopo ogni comando

[x] Iniettato in system prompt AI (commandHandler.ts):
    - taskTracker.getTaskContextString() → "Current task: ..."
    - Git branch, comandi recenti, stato task attivo/completato
    - Incluso sia in NL auto-translation che in /gpt query
```

**Note M4**:
- Memory matching è text-based (no AI embedding) — più veloce e affidabile per
  error matching locale
- 17 regole proattive coperte. Aggiungibili senza deploy: basta estendere
  PROACTIVE_SUGGESTIONS array
- Build + 12/12 test passano

---

### Milestone 5: Plugin System ✅ (Completato)

#### 5.1 — Plugin API ✅

```
[x] src/plugins/PluginSystem.ts — LensPlugin interface + PluginRegistry:
    - register/unregister + listPlugins
    - dispatchCommand (pre-exec, modifica/blocca comandi)
    - dispatchOutput (post-exec, logging/side effects)
    - dispatchSuggest (suggerimenti dopo ogni comando)
    - dispatchSystemPrompt (iniezione contesto AI)

[x] 4 hook points integrati:
    - onCommand: in commandHandler.ts handleSubmit, dopo alias expansion
    - onOutput: in useShellEvents.ts onExitCode, dopo command completion
    - onSuggest: in useShellEvents.ts onExitCode (mostrato in history)
    - onSystemPrompt: in commandHandler.ts, wrapping system prompt

[x] Due plugin esempio:
    - hello (demo): suggerimenti dopo git/npm + iniezione system prompt
    - git-status: rileva repo dirty, suggerisce add→commit→push→log
```

#### 5.2 — Refactoring Feature in Plugin (non fatto)

```
[ ] Da fare in futuro: estrarre safety checker, output renderer, alias manager
    in plugin built-in disattivabili singolarmente
```

**Note M5**:
- Documentazione in PLUGINS.md (API reference, esempio, FAQ)
- Plugin registrati nel bootstrap effect in useShellEvents.ts
- Dynamic loading da disco (~/.lens/plugins/) non implementato
- Comando /plugin per gestione runtime non implementato

```
[ ] Spostare in plugin built-in:
    - Safety checker → plugin safety
    - Background tasks → plugin bg
    - Project analyzer → plugin analyzer
    - Alias manager → plugin alias
    - Output renderer (ls, git) → plugin renderers

[ ] Ogni plugin:
    - Cartella propria in src/plugins/<name>/
    - Test propri
    - Disattivabile singolarmente (/plugin disable safety)
```

**Complessità**: Alta. Richiede un design API stabile prima di migrare le
feature esistenti. Una volta fatto, però, sblocca crescita esponenziale.

---

### Milestone 6: UX Rifinitura ✅ (Completato)

#### 6.1 — Copia Selettiva ✅

```
[x] src/modules/clipboard.ts:
    - copyToClipboard(text): usa pbcopy (macOS) / xclip (Linux)
    - sendNotification(title, message): usa osascript / notify-send

[x] Ctrl+Shift+C in GhostPrompt:
    - Copia ultime 20 righe shell output in clipboard
    - Mostra "[Clipboard] Copied last output" nella history
    - Import dinamico (non blocca il cold start)
```

#### 6.2 — Notifiche Native ✅

```
[x] BG task completion (>30 secondi):
    - In wireTaskManagerToStore, handler update event
    - Se patch.status = 'done' | 'failed' e elapsed >= 30s
    - macOS: osascript 'display notification'
    - Linux: notify-send
    - Mostra icona ✅/❌ + durata formattata
```

#### 6.3 — Tmux Integration (non implementato)

Il rilevamento tmux e la gestione display pane sono rimandati. Servono
principalmente per utenti che usano lens dentro tmux — minoranza.

**Note M6**:
- Clipboard utility è lazy-loaded (import dinamico in GhostPrompt)
- Notifiche silenziose (best-effort, catch error)
- Build + 12/12 test passano

---

### Milestone 7: Modalità Demone / IPC ✅ (Completato)

#### 7.1 — Lens come demone ✅

```
[x] src/daemon/DaemonServer.ts — server socket Unix:
    - ~/.lens/lens.sock
    - Accetta messaggi JSON: { type: "ask", query: "..." }
    - Risponde con streaming { type: "response", content: "..." } + { type: "done" }
    - Legge config da ~/.lens.json (provider, model, ollamaUrl)
    - startDaemon() / stopDaemon() / isDaemonRunning()

[x] src/daemon/AskClient.ts — client socket:
    - askDaemon(query) → si connette al socket, streama risposta a stdout
    - Gestisce errori (daemon non in esecuzione, JSON malformato)

[x] cli.ts — comandi CLI:
    - lens daemon              → avvia il demone in foreground
    - lens daemon --stop        → ferma il demone via PID file
    - lens ask <query...>       → invia query al demone, stampa risposta

[x] Gestione PID: ~/.lens/daemon.pid, pulito su stop
[x] Config: carica provider/model/ollamaUrl da ~/.lens.json
```

#### 7.2 — VS Code Extension (non implementato)

Richiederebbe un'estensione VS Code separata. Opzionale.

```
[ ] Comunicazione con demone lens:
    - Seleziona testo nell'editor → "Explain with Lens"
    - Apre pannello laterale con risposta streaming
    - "Fix this error" ⇒ manda errore + contesto a lens
```

---

## Stima Complessiva

| Milestone | Giorni | Priorità | Dipende da |
|-----------|--------|----------|------------|
| M0: Bonifica | 1-2 | 🔴 Alta | — |
| M1: Affidabilità | 3-5 | 🔴 Alta | M0 |
| M2: Session Restore | 3-4 | 🔴 Alta | M1 |
| M3: Performance | 3-5 | 🟡 Media | M0 |
| M4: AI Proattiva | 5-7 | 🟡 Media | M1, M2 |
| M5: Plugin System | 4-6 | 🟡 Media | M0 |
| M6: UX Rifinitura | 2-3 | 🟢 Bassa | M1 |
| M7: Demone/IPC | 3-4 | 🟢 Bassa | M4, M5 |

**Totale**: 24-36 giorni di lavoro effettivo. Circa 2 mesi part-time.

## Ordine Consigliato

```
Settimana 1:  M0 (bonifica) + M1 (affidabilità)
Settimana 2:  M2 (session restore) + inizio M3 (performance)
Settimana 3:  M5 (plugin system) + fine M3
Settimana 4:  M4 (AI proattiva)
Settimana 5:  M6 (UX) + M7 (demone) + integrazione
Settimana 6:  Test, bug fix, polimento, uso quotidiano
```

## Criteri di Successo

Lens diventa shell predefinita quando:

1. **Non ti accorgi che c'è** — startup < 200ms, zero falsi positivi nel
   classificatore shell/NL, output rendering fluido
2. **Ti salva almeno una volta al giorno** — fix suggestion pertinente, errore
   già visto e risolto, prossimo passo suggerito al momento giusto
3. **Non ti perde mai** — crash recovery, session restore, history sempre
   disponibile
4. **Si adatta a te** — plugin che risolvono i TUOI problemi specifici

Misurabile: se per una settimana non senti il bisogno di aprire iTerm2 + tmux
separatamente, lens ha vinto.
