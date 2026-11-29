# RUST-ANIMATION (`rust-stickman-metal`)

Applicazione grafica in Rust (basata su `wgpu`, `egui` e `winit`) per animazioni e labirinti su macOS.

---

## Come avviare il programma su Mac (senza saper programmare)

Ci sono due modi: **scaricare l'eseguibile pronto** (se è stato caricato nella sezione *Releases* di GitHub) oppure **compilarlo automaticamente** con pochi comandi copia-incolla nel Terminale.

---

### Opzione 1: Scaricare l'eseguibile pronto (da GitHub Releases)

1. Vai nella sezione **[Releases](https://github.com/arturotramontini/RUST-ANIMATION/releases)** del repository e scarica `RustAnimation.dmg`.
2. Apri `RustAnimation.dmg` con un doppio clic e trascina **`RustAnimation.app`** dentro la cartella **Applicazioni**.

> [!IMPORTANT]
> **Se macOS dice: *"RustAnimation.app è danneggiato e non può essere aperto"***
>
> È un blocco normale di macOS per le app scaricate da internet senza firma digitale Apple (il file **non** è danneggiato).
> Per sbloccarlo in 5 secondi:
> 1. Apri il **Terminale** (`Cmd + Spazio`, scrivi `Terminale` e premi Invio).
> 2. Incolla questo comando e premi Invio:
>    ```zsh
>    xattr -cr /Applications/RustAnimation.app
>    ```
> 3. Ora apri **RustAnimation** da **Applicazioni** con un doppio clic!

*(In alternativa, se invece appare "sviluppatore non identificato", vai in **Impostazioni di Sistema → Privacy e sicurezza** e clicca su **Apri comunque**).*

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
