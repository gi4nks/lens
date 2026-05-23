# Lens: Analisi per il Salto di Qualità

> Dopo 7 milestone e decine di fix, lens è un terminal assistant funzionante
> ma non ancora una shell primaria. Ecco cosa manca.

## Stato Attuale 🔴

| Issue | Stato | Note |
|-------|-------|------|
| Feedback shell/AI | ✅ | `✦ AI` label nel prompt |
| Onboarding | ✅ | Welcome message al primo avvio |
| AI conversazionale | ✅ | Conversation history per /gpt |
| Plugin esterno | ✅ | `/plugin load <path>` |
| ConfigView save | ✅ | Hint "Press s to save" |
| Error context | ✅ | Mostra righe di errore quando un comando fallisce |

---

## 1. UX: Il Gap Più Grande

### 1.1 — Modalità ibrida shell/NL confusa

L'utente non sa mai se sta parlando alla shell o all'AI. Oggi:
- Scrivi `ls` → va in PTY ✅
- Scrivi `dimmi i file` → va in AI ✅
- Scrivi `git log --oneline` → va in PTY ✅
- Scrivi `git log con grafico` → va in AI? O in PTY? ❌

**Il problema**: `ContextParser.isShellCommand()` è euristica. Fallisce su comandi
che sembrano shell ma non lo sono, e viceversa. L'utente non ha feedback visivo
su dove finirà il suo input finché non preme Invio.

**Serve**: un indicatore nel prompt che mostra "Shell mode" vs "AI mode" PRIMA
che l'utente prema Invio. Già esiste `isShell` in `GhostPrompt` (riga 33) ma
non viene mostrato all'utente.

### 1.2 — Onboarding inesistente

La prima volta che un utente avvia lens, vede:
```
❯
```

Nessun benvenuto, nessun hint, nessuna indicazione su come usarlo. I comandi
slash (`/help`, `/gpt`, `/models`) sono nascosti fino a quando l'utente non
li scopre da solo.

**Serve**: una schermata di benvenuto al primo avvio (tipo "Welcome to lens!
Type /help to see commands, or just type a command to run it.")

### 1.3 — ConfigView non salvabile

Per salvare le modifiche in `/config` bisogna premere `s`. Nessun utente lo sa.
L'AIProviderSelector chiude con Esc ma non salva. Il flusso è rotto.

**Serve**: o un salvataggio automatico a ogni modifica, o un hint visivo
"Press 's' to save" ben visibile.

### 1.4 — Feedback sulle azioni

- `/models` → mostra solo testo in history, sarebbe meglio una vista dedicata
- `/gpt` → streaming funziona ma se l'AI impiega tempo, l'utente non sa se sta
  pensando o se è morto
- Errore AI → mostra "[Error] ..." in history ma è facile perderselo nello
  scrolling

---

## 2. AI: Funzionale ma Non Magico

### 2.1 — Stateless

Ogni `/gpt` è una richiesta isolata. L'AI non ricorda cosa hai chiesto prima,
non sa cosa stai facendo (nonostante TaskTracker), non c'è conversazione.

**Serve**: un contesto di conversazione per sessione. Ogni `/gpt` dovrebbe
inviare gli ultimi N scambi come history, non solo il prompt corrente.

### 2.2 — Sistema di suggerimenti debole

I suggerimenti proattivi (M4.2) sono rule-based con 17 regole fisse. Non
imparano dal comportamento dell'utente. `git add` → `git commit` va bene
ma non tiene conto che l'utente potrebbe preferire `git commit -am`.

**Serve**: un meccanismo di apprendimento. Se l'utente ignora sempre un
suggerimento, smettere di mostrarlo. Se l'utente fa sempre `git add .` poi
`git commit -m "..."`, suggerire quella sequenza.

### 2.3 — Output pauroso

Quando l'AI risponde, il testo scorre nella history. Se l'utente fa scrolling,
perde il contesto. Se la risposta è lunga, riempie la history.

**Serve**: un pannello laterale per le risposte AI, separato dalla shell output.
(O era nella M6.3 tmux integration — ma anche senza tmux, un'area dedicata.)

### 2.4 — NL auto-translation fragile

"dimmi i file in questa cartella" → l'AI deve restituire JSON con suggerimenti.
Se l'AI non restituisce JSON valido, l'utente vede solo un errore di parsing.
La UX è: "ho chiesto una cosa e non è successo niente".

**Serve**: fallback — se il JSON non è valido, mostra la risposta come testo
invece di un errore. E fallback shell — se l'AI non risponde, esegui il
comando più probabile direttamente.

---

## 3. Shell: Il Valore Reale

### 3.1 — Shell con Superpoteri

Oggi lens è "una shell normale + AI". Dovrebbe essere "una shell che sa cosa
vuoi fare":

- **Command preview**: mostra cosa FARÀ un comando prima di eseguirlo
  (`rm -rf /` → "WARNING: This will delete everything!")
- **Smart autocomplete**: non solo file, ma comandi interi basati sul contesto
  (stai in una git repo → suggerisci `git status`)
- **Error context**: quando un comando fallisce, mostra SOLO le righe di errore
  rilevanti, non tutto l'output

### 3.2 — PTY ancora fragile

Il PTY può desincronizzarsi dallo store. Succede quando:
- Un comando produce output prima che `lastShellCmdRef` venga impostato
- OSC 9001 (exit code) non viene emesso (shell personalizzate, ambienti docker)
- La shell va in modalità interattiva (vim, less, htop)

**Serve**: 
- Timeout sul exit code (se dopo 30s non arriva, assume completed)
- Rilevamento modalità interattiva (se l'output contiene sequenze di controllo
  tipiche di editor, disabilita l'echo check)
- Fallback: se la PTY sembra bloccata, riavvia la shell

### 3.3 — Performance su comandi pesanti

M3 ha migliorato la situazione con throttling e spill, ma:
- `git log --all --oneline --graph` con 10000 commit → lento
- `find / -name "*.ts" 2>/dev/null` → overflow istantaneo
- Nessuna indicazione di progresso per comandi lunghi

---

## 4. Plugin: Potenziale Inespresso

### 4.1 — Zero plugin esterni

La Plugin API esiste ma ci sono solo 2 plugin built-in. Non c'è modo per un
utente di scrivere e caricare un plugin senza modificare il codice.

**Serve**: 
- `/plugin load <path>` — carica un plugin da file
- `~/.lens/plugins/` — directory sorvegliata per auto-caricamento
- Un plugin di esempio pubblicato su npm o GitHub

### 4.2 — Hook limitati

Mancano hook importanti:
- `onRender` — per personalizzare il rendering dell'output
- `onKeypress` — per catturare tasti specifici
- `onInit` — per eseguire codice all'avvio della shell

---

## 5. Testing e Affidabilità

### 5.1 — Copertura quasi zero

12 test per l'orchestration engine e il context parser. Il cuore di lens
(PTY, command handler, AI streaming) non ha test.

**Serve**: test di integrazione per:
- handleSubmit (almeno i percorsi principali: shell, AI, slash)
- onData + onExitCode (PTY output parsing)
- Plugin hook dispatch

### 5.2 — Nessun monitoraggio

Se lens crasha, non c'è modo di sapere perché. Il crash recovery (M1) ripristina
la sessione, ma la causa del crash rimane sconosciuta.

**Serve**: un log file (~/.lens/lens.log) con errori, warning, e eventi
importanti. Visualizzabile con `/log` o come file.

---

## Priorità

| Area | Impatto | Sforzo | Priorità |
|------|---------|--------|----------|
| UX: Feedback modalità shell/NL | Alto | 1 giorno | 🔴 |
| UX: Onboarding | Alto | 1 giorno | 🔴 |
| AI: Contestualizzazione conversazione | Alto | 2 giorni | 🔴 |
| Shell: Error context | Alto | 2 giorni | 🔴 |
| Plugin: Caricamento esterno | Alto | 2 giorni | 🔴 |
| UX: ConfigView save | Medio | 1 giorno | 🟡 |
| AI: NL fallback testuale | Medio | 1 giorno | 🟡 |
| Shell: PTY robustness | Medio | 3 giorni | 🟡 |
| Testing: Integrazione critica | Medio | 3 giorni | 🟡 |
| Plugin: Hook mancanti | Basso | 2 giorni | 🟢 |
| Monitoraggio: Log file | Basso | 1 giorno | 🟢 |

## Conclusione

Lens oggi è un **prototipo funzionante** con tutte le feature giuste ma
realizzate a livello "MVP". Manca la **rafinatezza** che trasforma uno
strumento usabile in uno strumento indispensabile.

Il salto di qualità non è una nuova feature — è **fare le feature esistenti
così bene che l'utente non ci pensa più**. Ogni attrito (dubbio su dove finisce
l'input, ConfigView che non salva, `/gpt` senza contesto) è un motivo per
tornare al terminale nudo.

La priorità numeri 1 in assoluto: **mostrare all'utente cosa sta succedendo**.
Modalità shell/AI, risposta AI che streamma, errore contestuale. Tutto il resto
viene dopo.
