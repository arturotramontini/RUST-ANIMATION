# RUST-ANIMATION (`rust-stickman-metal`)

Applicazione grafica in Rust (basata su `wgpu`, `egui` e `winit`) per animazioni e labirinti su macOS.

---

## Come avviare il programma su Mac (senza saper programmare)

Ci sono due modi: **scaricare l'eseguibile pronto** (se è stato caricato nella sezione *Releases* di GitHub) oppure **compilarlo automaticamente** con pochi comandi copia-incolla nel Terminale.

---

### Opzione 1: Scaricare l'eseguibile pronto (da GitHub Releases)

1. Vai nella sezione **[Releases](https://github.com/arturotramontini/RUST-ANIMATION/releases)** del repository e scarica il file per Mac (es. `rust-stickman-metal` o un file `.zip`).
2. Se è un `.zip`, fai doppio clic per estrarlo.
3. **Abilitare l'eseguibile su macOS (importante)**:
   Poiché l'app non è firmata con un certificato Apple Developer, macOS la bloccherà al primo avvio. Per sbloccarla:

   - **Metodo grafico (più semplice):**
     1. Fai **clic destro** (o `Control + clic`) sul file `rust-stickman-metal` e scegli **Apri**.
     2. Se appare un avviso che dice *"Impossibile aprire perché proviene da uno sviluppatore non identificato"*, clicca su **Fine** / **Annulla**.
     3. Apri **Impostazioni di Sistema** → **Privacy e sicurezza**.
     4. Scorri in basso fino alla sezione **Sicurezza**: vedrai un messaggio su `rust-stickman-metal` con il pulsante **Apri comunque**. Cliccalo e conferma.

   - **Metodo rapido da Terminale (alternativa):**
     Apri l'app **Terminale** (la trovi con Spotlight `Cmd + Spazio` cercando `Terminale`), trascina il file dentro la finestra dopo aver scritto `xattr -cr ` e premi Invio:
     ```zsh
     xattr -cr /percorso/del/file/rust-stickman-metal
     chmod +x /percorso/del/file/rust-stickman-metal
     ```
     Poi potrai avviarlo con un doppio clic.

---

### Opzione 2: Scaricare e avviare da Terminale (compilazione automatica)

Se non trovi un eseguibile già pronto nelle *Releases*, puoi far compilare il programma direttamente al tuo Mac in 3 passaggi:

1. **Apri il Terminale** (`Cmd + Spazio`, scrivi `Terminale` e premi Invio).

2. **Installa Rust** (se non è già installato), incollando questo comando e premendo Invio (quando chiede conferma, premi `1` e Invio):
   ```zsh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```
   Al termine, chiudi e riapri il Terminale (oppure esegui `source "$HOME/.cargo/env"`).

3. **Scarica il progetto e avvialo**:
   ```zsh
   git clone https://github.com/arturotramontini/RUST-ANIMATION.git
   cd RUST-ANIMATION
   cargo run --release
   ```
   *(La prima volta impiegherà qualche minuto per scaricare le librerie e compilare; le volte successive sarà immediato).*

---

### Note
- I salvataggi dei labirinti si trovano nella cartella `saves/`.
