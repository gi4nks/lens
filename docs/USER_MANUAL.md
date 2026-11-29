# Manuale d'Uso — Lens

**Lens** è un wrapper terminale nativo in Rust con assistente AI integrato. Mantiene intatto il comportamento del tuo terminale (`scrollback`, colori, `vim`, `ssh`, `htop`, Ctrl+C) aggiungendo storia intelligente, AI streaming, automazione `/goal`, policy deterministiche con Harriet e memoria personale con Sapiens.

---

## 1. Primo Avvio e Configurazione

Avvia Lens semplicemente eseguendo:
```bash
lens
```

All'avvio vedi il banner compatto con versione, provider/modello attivo e stato di Harriet:
```text
lens v0.1.0  omlx/qwen3.5:9b-mlx  harriet:on  | ? ask · /goal · /config · /help
```

Per vedere **tutte** le impostazioni configurabili e i relativi comandi:
```text
/config
```
(oppure `/settings`).

### Configurare Provider e Modello AI
- **oMLX (self-hosted)**:
  ```text
  /omlx http://parmenide:8001/v1 <api_key>
  ```
- **Ollama (locale)**:
  ```text
  /ollama http://localhost:11434
  ```
- **OpenCode / OpenAI / Anthropic / Gemini**:
  ```text
  /provider openai
  /apikey openai sk-...
  ```
- **Scegliere il modello**:
  ```text
  /models
  /model qwen3.5:9b-mlx
  ```

### Impostazioni inline extra
```text
/config set shell /bin/zsh
/config set editor nvim
/config set history_max 5000
/config set show_cmd_id on
```

---

## 2. Comandi Shell, Alias e Storico Smart

Ogni comando digitato al prompt viene eseguito direttamente nella tua shell (`zsh` di default).

### Alias rapidi
```text
/alias gs git status
/alias
/alias rm gs
```

### ID comandi, Ricerca e Riesecuzione (`!<id>` / `/rerun`)
Al termine di ogni comando (inclusi `?` e `/gpt`), Lens salva l'esecuzione in `~/.lens/lens.db` (mascherando automaticamente eventuali secret come token, API key e password) e stampa un badge discreto `[#42 · 12ms]`.

- **Cercare nello storico**:
  ```text
  /history                  # ultimi 20 comandi
  /history cargo            # ricerca full-text FTS5
  /history --failed         # solo comandi falliti
  /history --cwd            # solo nella directory corrente
  /history --since 24h      # ultime 24 ore (supporta m, h, d)
  ```
- **Ultimi comandi**:
  ```text
  /last                     # ultimo comando fallito
  /last 10                  # ultimi 10 comandi
  /last 5 --failed          # ultimi 5 falliti
  ```
- **Rieseguire per ID**:
  ```text
  !42                       # riesegue subito il comando o la query AI #42
  /rerun 42 --dry-run       # mostra cosa verrebbe eseguito senza lanciarlo
  ```
- **Statistiche e suggerimenti alias**:
  ```text
  /stats
  ```
- **Pulizia storico**:
  ```text
  /history clear confirm
  ```

---

## 3. Assistente AI (`?`, `/gpt`, `/fix`, `/nl`)

- **Domanda veloce** (con contesto della directory corrente e rendering Markdown ANSI):
  ```text
  ? cosa contiene questa cartella?
  /gpt spiega la differenza tra git merge e git rebase
  ```
  Le domande `?` e `/gpt` vengono salvate sia in `lens.db` (rieseguibili con `!<id>`) sia nel log di sessione esportabile con `/export [file.md]`.

- **Diagnosi ultimo errore**:
  ```text
  /fix
  ```

- **Routing automatico linguaggio naturale (`/nl`)**:
  ```text
  /nl on
  ```
  Quando è attivo, il prompt mostra `[nl]`: se scrivi una frase che non è un comando presente nel `$PATH`, un built-in o un alias (es. `trova i file più grandi di 10MB`), Lens la invia automaticamente all'AI. Disattivalo con `/nl off`.

---

## 4. Agente Autonomo `/goal`

Per obiettivi multi-step nella directory corrente (max 8 step, rilevamento stagnazione e conferme interattive prima di modifiche/comandi):
```text
/goal controlla git status, esegui i test e dimmi se ci sono problemi
```

- I run vengono salvati in `~/.lens/goals.json`.
- Consulta i run passati con `/goals` o `/goals <id>` (o da fuori REPL con `lens goals [id]`).

---

## 5. Task in Background (`/bg`, `/tasks`, `/output`)

Per comandi lunghi senza bloccare il prompt:
```text
/bg cargo build --release
/tasks
/output 1
```

---

## 6. Sicurezza e Policy (Harriet)

Lens integra la CLI deterministica `harriet` (se presente nel `$PATH`) più un `SafetyChecker` locale (`~/.lens_safety.json`):
```text
/harriet            # mostra stato e percorso binario
/harriet on         # abilita il gate Harriet
/harriet off        # disabilita il gate Harriet
/harriet doctor     # verifica configurazione e regole Harriet
```
Comandi distruttivi (es. `rm -rf /`, `git push --force`) vengono intercettati prima dell'esecuzione con richiesta di conferma esplicita `[y/N]`.

---

## 7. Memoria Personale (Sapiens)

Se usi il servizio Sapiens:
```text
/sapiens url http://platone:8787
/sapiens scope personal
/sapiens test
/sapiens search architettura lens
/sapiens documents roadmap
/sapiens remember "Preferisco test unitari veloci in Rust"
/sapiens proposals
/sapiens confirm <id>
/sapiens reject <id>
```
*(Imposta `SAPIENS_TOKEN` nell'ambiente o `sapiensToken` in `~/.lens/config.json` se il server richiede autenticazione Bearer.)*

---

## 8. Uso da CLI e Daemon

Puoi usare Lens anche senza aprire il REPL interattivo:
```bash
lens ask "riassumi git log"
lens goal "verifica stato del repository"
lens goals
lens history cargo
lens exec -- cargo test

# Modalità daemon (Unix socket ~/.lens/lens-rust.sock)
lens daemon &
lens ask --daemon "spiega questo errore"
lens ask --daemon --goal "controlla git status"
lens daemon --stop
```
