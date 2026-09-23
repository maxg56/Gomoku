# Gomoku

IA de Gomoku en Rust (projet 42) : plateau 19×19, captures de paires, interdiction du double-trois, règle de capture en fin de partie. L'IA utilise un minimax avec élagage alpha-bêta et approfondissement itératif. Elle a un budget de 450 ms par coup. L'interface graphique est faite avec `eframe`/`egui`.

> Ce README décrit le code de `main`. Les limites connues sont signalées dans le texte avec le numéro de l'issue GitHub qui les suit.

---

## Sommaire

- [Compilation et lancement](#compilation-et-lancement)
- [Modes de jeu](#modes-de-jeu)
- [Règles implémentées](#règles-implémentées)
- [Architecture de l'IA](#architecture-de-lia)
- [Interface graphique](#interface-graphique)
- [Bonus](#bonus)
- [Tests et CI](#tests-et-ci)
- [Mesurer les performances](#mesurer-les-performances)
- [Arborescence](#arborescence)

Le document de préparation à la soutenance est dans [`docs/DEFENSE.md`](docs/DEFENSE.md).

---

## Compilation et lancement

Il faut une toolchain Rust stable (`cargo`). Sous Linux, `eframe` a besoin des bibliothèques de fenêtrage habituelles (X11/Wayland, OpenGL).

```bash
make            # cargo build --release, puis copie target/release/Gomoku à la racine
./Gomoku

make clean      # cargo clean
make fclean     # cargo clean + suppression du binaire ./Gomoku
make re         # fclean + all

cargo run --release   # équivalent sans passer par le Makefile
```

Le binaire s'appelle **`Gomoku`** (`[[bin]]` dans `Cargo.toml`). Le profil release active `opt-level = 3`, `lto = true` et `codegen-units = 1`.

Dépendances (`Cargo.toml`) : `eframe 0.31` (egui n'est pas une dépendance directe, il est réexporté par `eframe::egui`), `rand 0.8` pour les clés Zobrist, et `serde` / `serde_json` pour la sauvegarde des parties. La feature cargo `debug` (`cargo run --release --features debug`) affiche sur stderr les statistiques de chaque recherche (profondeur, temps, nœuds, hits TT).

---

## Modes de jeu

On choisit le mode dans le panneau de droite. Changer de mode relance une partie. **Noir commence toujours.**

| Mode | Description |
|---|---|
| **Human vs AI (AI = White)** | Mode par défaut au lancement. L'humain joue Noir et l'IA répond automatiquement. |
| **Human vs AI (AI = Black)** | L'IA ouvre la partie. |
| **Human vs Human** (hotseat) | Deux joueurs sur la même machine. Après chaque coup, une IA de suggestion (profondeur max 8, 200 ms) propose un coup au joueur suivant. Il s'affiche sur le plateau par un `?`. |
| **AI vs AI** | Deux instances d'IA indépendantes jouent l'une contre l'autre. Ce mode sert au debug et au réglage de l'heuristique. |

---

## Règles implémentées

Le code des règles est dans `src/board.rs` (pose, captures) et `src/rules.rs` (validité des coups, victoire).

### Victoire

- **Alignement** : 5 pierres consécutives ou plus, horizontalement, verticalement ou en diagonale.
- **Captures** : 5 paires capturées (10 pierres) donnent la victoire immédiatement.

### Captures

- Poser une pierre qui encadre **exactement deux** pierres adverses (`X O O X`) les retire du plateau, dans les 8 directions. Un seul coup peut capturer plusieurs paires.
- Une pierre seule ou 3 pierres adverses ou plus ne sont pas capturables.
- **On peut jouer dans une position encadrée sans être capturé.** Si l'on pose une pierre qui complète soi-même `X O O X` (on est `O`), rien n'est capturé. `find_captures` ne cherche que les captures faites *par* le joueur qui pose. C'est ce que dit le sujet 42.

### Règle de capture en fin de partie

Elle est implémentée dans `check_victory` (`src/rules.rs`). Quand le joueur qui vient de jouer aligne 5 pierres :

1. Pour chaque pierre de l'alignement, on vérifie si l'adversaire peut la capturer au coup suivant (`Board::is_capturable`).
2. Si retirer une de ces pierres casse l'alignement, la victoire n'est pas accordée et la partie continue. L'adversaire doit casser la ligne.
3. Si l'adversaire a déjà 4 paires, cette capture serait sa 5ᵉ. **L'adversaire gagne alors par capture.**

Limites connues (#13) :
- Au point 3, la victoire est accordée tout de suite, sans que la capture soit jouée.
- La recherche de l'IA utilise `check_victory_fast`, qui ignore cette règle : dans l'arbre, un 5 cassable compte comme une victoire.

### Double-trois interdit

- Un **free-three** est un trois qui, s'il n'est pas bloqué, devient un quatre ouvert. On le détecte avec 4 motifs de 6 cases : `_ _XXX_`, `_XXX_ _`, `_X_XX_`, `_XX_X_` (constante `FREE_THREES` dans `src/board.rs`).
- Un coup qui crée **deux free-threes** dans deux directions différentes est interdit. L'algorithme est détaillé dans [`docs/DEFENSE.md`](docs/DEFENSE.md#3-détection-du-double-trois).
- **Exception** : un coup qui capture une paire est toujours légal, même s'il forme un double-trois.
- Limite connue (#9) : la fenêtre de recherche peut compter un free-three qui existait déjà et qui ne passe pas par le coup joué.

### Double-quatre

Le sujet n'interdit que le double-trois : **le double-quatre est légal**. Sur `main`, `is_valid_move` le refuse encore (`is_double_four_move`). La correction est suivie par #8 et le test `audit_double_four_forbidden` est `#[ignore]` en attendant.

---

## Architecture de l'IA

Le code est dans `src/ai/`. L'explication détaillée, avec les poids de l'heuristique, est dans [`docs/DEFENSE.md`](docs/DEFENSE.md).

| Fichier | Rôle |
|---|---|
| `minimax.rs` | `MinimaxAI` : approfondissement itératif, fenêtres d'aspiration, minimax alpha-bêta en PVS, null-move pruning, killer moves, history heuristic, recherche de quiescence |
| `transposition.rs` | Table de transposition à taille fixe (2²² entrées de 24 octets, ≈ 96 Mo), indexée par hash Zobrist |
| `move_gen.rs` | Génération et tri des coups candidats |
| `heuristic/patterns.rs` | Table de 243 motifs (fenêtres de 5 cases en base 3) et scores d'alignement |
| `heuristic/eval.rs` | `evaluate_position` (évaluation complète) et `quick_move_score` (score rapide d'un coup, utilisé pour le tri) |
| `heuristic/cache.rs` | Caches incrémentaux (score des motifs, pierres capturables, menaces), mis à jour par `make_move_with_caches` |

La recherche en bref :

- **Approfondissement itératif** de la profondeur 1 à `max_depth` (15 pour l'IA de jeu). La recherche s'arrête quand le budget de temps (450 ms) est presque écoulé. On garde le meilleur coup de la dernière profondeur **terminée**.
- **Alpha-bêta** en variante PVS (fenêtre nulle puis re-recherche), avec **fenêtres d'aspiration** (±50, doublées jusqu'à 2000).
- **Table de transposition** : clé Zobrist sur 64 bits et second hash Zobrist indépendant pour vérifier les collisions. La table stocke la borne (exacte, inférieure, supérieure) et le meilleur coup. Elle n'est pas vidée entre deux coups.
- **Ordre des coups** : le coup de la TT d'abord, puis 2 killer moves par profondeur, puis le reste trié par history heuristic.
- **Null-move pruning** (R = 2) et **quiescence** (3 plis au plus, captures et quatres uniquement, 5 meilleurs coups).
- **Génération de coups** : cases vides à distance ≤ 2 d'une pierre, coups illégaux filtrés. On cherche par priorité les coups gagnants, puis le blocage d'un 5 adverse, puis les quatres (les siens et ceux de l'adversaire), puis ses propres trois (les 5 meilleurs). S'il n'y en a pas, on garde les 10 meilleurs candidats selon un score tactique.
- **Heuristique** : motifs d'alignement (fenêtres de 5), paires capturées, pierres capturables, menaces (quatres ouverts ou fermés, trois ouverts), bonus pour les doubles menaces et pénalités défensives. Les scores sont maintenus **incrémentalement** : seules les lignes autour du dernier coup sont recalculées.

Limites connues :
- Profondeur ≥ 10 pas toujours atteinte en 450 ms en ouverture et en milieu de partie (#10).
- Caches incrémentaux faux après une capture (#11).
- La clé TT ne tient compte ni des captures ni du joueur au trait, et un timeout pollue la table (#12).
- Chaque `MinimaxAI` alloue sa propre TT. La GUI en crée 4, soit environ 384 Mo (#15).
- La recherche n'est pas parallélisée.

---

## Interface graphique

La fenêtre fait 900×650 au départ (800×600 au minimum). Le plateau est à gauche et le panneau d'informations à droite.

**Plateau**
- **Clic gauche** sur une intersection : poser une pierre. Si le coup est illégal (case occupée, double-trois), un message apparaît en bas du panneau.
- Le dernier coup est marqué d'un point rouge.
- En mode hotseat, le coup suggéré est affiché par un `?` semi-transparent.
- **Ctrl+Z** : annuler, **Ctrl+Y** (ou Ctrl+Shift+Z) : rétablir (voir [Bonus](#bonus)).

**Panneau de droite, de haut en bas**
- Joueur au trait (ou vainqueur en fin de partie).
- **Captures** : barre de progression `n/5 pairs` pour chaque joueur.
- **AI Timer** : durée du dernier calcul de l'IA en ms. La couleur est verte sous 300 ms, orange jusqu'à 500 ms, rouge au-delà. En dessous : profondeur atteinte, nœuds explorés et numéro du coup.
- **Advantage** : courbe de l'évaluation heuristique (Noir − Blanc) au fil de la partie.
- **AI Time / move** : historique des temps de calcul, avec une ligne de repère à 500 ms.
- **Debug mode** (case à cocher) : score heuristique de chaque joueur, avantage, trois ouverts, quatres ouverts et quatres fermés détectés, coup suggéré en coordonnées `A1`–`T19` (sans la lettre I).
- Choix du **mode de jeu** et bouton **New Game**.

Sur `main`, l'IA calcule dans le thread de l'interface, qui se fige donc pendant la réflexion (jusqu'à environ 450 ms). Le timer affiche la durée du dernier coup. Le calcul en arrière-plan avec un timer en direct est en cours dans la PR #25 (issue #14).

---

## Bonus

Tout est dans `src/gui/` : le code de l'IA (`src/ai/`) et du plateau n'est pas modifié.

**Annuler / rétablir** (boutons *Undo* / *Redo*, Ctrl+Z / Ctrl+Y)
- L'historique complet des actions (pierres et choix de couleur des ouvertures swap) est gardé dans `gui/game.rs`. Annuler reconstruit la position en rejouant les actions depuis le plateau vide (au plus 361 coups), ce qui ne dépend que de `Board::make_move` et de `rules`.
- En Humain vs IA, annuler revient au tour précédent de l'humain (en général 2 demi-coups). En IA vs IA, annuler ou rétablir met la partie en pause.
- Les courbes (avantage, temps par coup) sont recalculées depuis l'historique et restent cohérentes.
- Annuler pendant que l'IA réfléchit est sans risque : la recherche en cours est invalidée (numéro de génération) et son résultat est ignoré.

**Difficulté** (section *Difficulty*)
- Curseurs *max depth* (1 à 30) et *time (ms)*, appliqués aux IA de jeu à partir du coup suivant. Par défaut : 15 et 450 ms.
- Le temps est borné à **500 ms** (limite obligatoire du sujet). Il faut cocher *Allow > 500 ms* pour aller au-delà, et un avertissement s'affiche alors. Le minimum est 100 ms : sous environ 50 ms, l'approfondissement itératif ne lance aucune itération.

**Sauvegarde / chargement JSON** (section *Save / Load*)
- Le fichier (par défaut `gomoku_save.json`, chemin modifiable dans le champ texte) contient le mode, la règle d'ouverture et la liste des actions :
  ```json
  {"format": "gomoku-save", "version": 1, "mode": "HumanVsAiWhite", "opening": "Swap2",
   "actions": [{"Move": {"x": 9, "y": 9}}, {"Choose": "TakeBlack"}]}
  ```
- Au chargement, les actions sont rejouées et validées une par une. Un fichier absent, trop gros (> 1 Mo), mal formé ou contenant un coup illégal affiche un message d'erreur et la partie en cours n'est pas modifiée.

**Règles d'ouverture** (liste *Opening rule*, change de partie)
- **Standard** : aucune contrainte.
- **Pro** : la 1ʳᵉ pierre noire est au centre, la 2ᵉ pierre noire (3ᵉ coup) est à au moins 3 intersections du centre, donc hors du carré central 5×5 (affiché en rouge). Blanc n'a pas de contrainte. Si l'IA propose un coup refusé, elle joue le meilleur coup légal selon une évaluation statique à 1 coup.
- **Swap** : le joueur 1 pose 3 pierres (noire, blanche, noire), puis le joueur 2 choisit sa couleur. La partie reprend avec Blanc.
- **Swap2** : comme Swap, mais le joueur 2 peut aussi poser 2 pierres de plus (blanche, noire) et laisser le joueur 1 choisir sa couleur.
- Le joueur 1 est l'humain en *Human vs AI (AI = White)*, l'IA en *Human vs AI (AI = Black)*. Quand l'IA est le joueur 1, elle pose une ouverture fixe près du centre. Quand elle doit choisir, elle prend la couleur que l'heuristique favorise (`evaluate_position` Noir − Blanc). Elle ne choisit jamais « poser 2 pierres ».

**Spectateur IA vs IA**
- Pause / reprise, *Step* (une action pendant la pause) et délai entre deux coups (0 à 3 s).
- Liste des derniers coups de l'IA avec l'évaluation de la recherche, la profondeur atteinte et le temps.
- Le score de chaque coup racine (top-N) n'est pas affiché : la recherche ne l'expose pas, et l'ajouter demande de modifier `src/ai/minimax.rs`.

---

## Tests et CI

```bash
cargo test                                   # tous les tests (quelques secondes une fois compilé)
cargo test --release bench_100_moves_average -- --ignored --nocapture   # benchmark 100 coups
cargo test --release audit_ -- --ignored --nocapture   # tests d'audit ignorés (bugs ouverts, benchmark)
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

- `src/tests.rs` couvre le plateau, les captures, la victoire par alignement et par captures, le double-trois, la règle de capture en fin de partie, le hash Zobrist, et vérifie que l'IA joue un coup gagnant et bloque une victoire adverse.
- `src/rules_tests.rs` : captures dans les 8 directions (et les 8 à la fois), pas de capture pour 1 ou 3+ pierres, coup joué dans une position flanquée sans être capturé, victoire par 10 pierres capturées via de vrais coups, règle de capture en fin de partie dans les 4 directions (cassable, cassée, ignorée, adversaire à 4 paires), double-trois (`_XXX_`, `_X_XX_`, `_XX_X_` pour chaque position de la pierre jouée et chaque direction, formes bloquées, `O_XXX_O`, bords et coin, exception de capture), double-quatre légal, et `make_move` / `undo_move` qui restaurent exactement l'état (cases, captures, hash, caches, dernier coup) sur des parties aléatoires.
- `src/ai_tests.rs` : relations d'ordre de l'heuristique (3 ouvert > 3 fermé, 4 ouvert > 4 fermé, double menace > menace simple, captures monotones, symétrie des couleurs), coups gagnants et menaces aux deux extrémités d'une ligne dans les 4 directions, IA contre joueur aléatoire (l'IA doit gagner toutes les parties), et le benchmark 100 coups.
- `src/audit_tests.rs` contient des tests de régression de l'audit. Ceux qui échouent encore sont marqués `#[ignore = "issue #N: ..."]`.
- `src/gui/` a ses propres tests, sans affichage : historique undo/redo, aller-retour JSON et fichiers invalides, règles d'ouverture, machine à états Swap/Swap2, et logique de l'application (invalidation des recherches, pause du spectateur, réglages).
- **Benchmarks** : il n'y a pas de `cargo bench` / criterion (le crate est un binaire seul, cela demanderait d'extraire une bibliothèque). Les benchmarks sont des tests `#[ignore]` à lancer en release : `bench_100_moves_average_under_500ms` (auto-jeu de 100 coups avec les réglages de la GUI, temps moyen < 500 ms, avec log des temps, profondeurs et nœuds) et `bench_100_moves_min_depth_10` (même mesure, exige en plus une profondeur minimale ≥ 10). Ils restent ignorés car ils dépendent de la machine.

La CI GitHub Actions (`.github/workflows/ci.yml`) tourne sur chaque PR et chaque push vers `main`, avec `RUSTFLAGS=-D warnings`. Elle vérifie rustfmt, clippy, `cargo test --all-targets --all-features` et `make` (plus la présence de l'exécutable `./Gomoku`).

---

## Mesurer les performances

Ce README ne donne volontairement aucun chiffre : ils dépendent de la machine et changent avec les correctifs en cours. Deux façons de mesurer :

1. **Pendant une partie** : à chaque coup, l'IA écrit une ligne sur la sortie d'erreur :
   ```
     Depth: <profondeur terminée> | Time: <ms> | Nodes: <nœuds> | TT hits: <n> (<%>)
   ```
   Lancer `./Gomoku 2> perf.log` en mode AI vs AI, puis faire la moyenne des colonnes.
2. **Benchmark d'auto-jeu** : 30 coups d'une IA (profondeur max 15, 450 ms) contre elle-même, avec en sortie les profondeurs, les temps, le temps moyen, la profondeur minimale et moyenne, et les nœuds par seconde :
   ```bash
   cargo test --release audit_selfplay_depth -- --ignored --nocapture
   ```

Le temps par coup est borné par construction : l'approfondissement itératif ne commence pas de nouvelle profondeur s'il reste moins de 50 ms sur les 450, et une profondeur interrompue est abandonnée. La profondeur atteinte dépend de la position. L'objectif ≥ 10 est suivi par #10.

---

## Arborescence

```
src/
├── main.rs              # Point d'entrée : ouvre la fenêtre eframe
├── board.rs             # Plateau, pose/retrait, captures, Zobrist, make/undo
├── rules.rs             # Validité des coups (double-trois), victoire, règle de capture en fin de partie
├── tests.rs             # Tests unitaires
├── audit_tests.rs       # Tests de régression / audit (certains #[ignore])
├── rules_tests.rs       # Couverture des règles (captures, fin de partie, double-trois, make/undo)
├── ai_tests.rs          # Heuristique, génération de coups, IA vs aléatoire, benchmark 100 coups
├── ai/
│   ├── mod.rs
│   ├── minimax.rs       # Recherche : ID, alpha-bêta/PVS, null-move, killers, history, quiescence
│   ├── move_gen.rs      # Génération et tri des coups
│   ├── transposition.rs # Table de transposition
│   └── heuristic/
│       ├── mod.rs
│       ├── patterns.rs  # Table de motifs 3^5, scores des fenêtres
│       ├── eval.rs      # evaluate_position, quick_move_score
│       └── cache.rs     # Caches incrémentaux, make_move_with_caches
└── gui/
    ├── mod.rs           # GomokuApp (état), GameMode, réglages IA, spectateur
    ├── app.rs           # Boucle eframe::App::update, raccourcis clavier
    ├── ai_worker.rs     # Recherche IA dans un thread, numéros de génération
    ├── game.rs          # Historique des actions, undo/redo par rejeu
    ├── opening.rs       # Règles d'ouverture (Standard, Pro, Swap, Swap2)
    ├── save.rs          # Sauvegarde / chargement JSON
    ├── game_logic.rs    # Jouer un coup, déclencher l'IA, suggestions
    ├── board_renderer.rs# Dessin du plateau, clics
    └── sidebar.rs       # Panneau latéral (timer, captures, courbes, debug, modes, bonus)
```
