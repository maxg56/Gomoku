# Gomoku

Un jeu de Gomoku avec captures, écrit en Rust, et une IA qui choisit chaque coup en moins d'une demi-seconde. Projet de l'école 42 : la recherche et les règles sont écrites sans bibliothèque de jeu ni d'IA, et l'interface utilise egui.

![Partie complète entre deux IA, en temps réel : 51 coups, victoire de Noir par captures](docs/images/partie-ia.gif)

*Une partie complète entre deux IA, en temps réel.*

## Points forts

- **Profondeur** : l'IA anticipe au moins 10 coups d'avance, 14 en moyenne (un coup = une pierre posée).
- **Vitesse** : 210 ms par coup en moyenne, 451 ms au maximum, sur un seul cœur.
- **Algorithme** : recherche alpha-bêta avec approfondissement itératif, table de transposition et évaluation mise à jour à chaque coup.
- **Règles complètes** : captures par paires, double-trois interdit, alignement de cinq cassable par une capture, et quatre règles d'ouverture.
- **Interface fluide** : l'IA calcule dans un thread séparé. On peut jouer contre elle, à deux, ou regarder deux IA s'affronter.
- **Tests** : 197 tests automatiques passent. 40 parties complètes entre IA se terminent sans coup illégal.

Mesures de profondeur et de vitesse : 100 coups joués par l'IA contre elle-même, sur un portable AMD Ryzen 5 7520U. Détails dans [Performances](#performances).

## Lancer le jeu

Il faut [Rust](https://rustup.rs) (version stable). Depuis le dossier du projet :

```bash
cargo run --release
```

La première compilation prend quelques minutes. Le jeu s'ouvre ensuite sur une partie contre l'IA : cliquez sur une intersection pour poser une pierre.

| Partie en cours | Modes, ouvertures et positions de démonstration |
|---|---|
| ![Partie entre deux IA au 41e coup, avec les captures et les derniers coups analysés](docs/images/partie.png) | ![Choix du mode de jeu, de la règle d'ouverture et des positions de démonstration](docs/images/reglages.png) |

---

# Documentation technique

Pour aller plus loin, [`docs/DEFENSE.md`](docs/DEFENSE.md) détaille l'algorithme de recherche, chaque poids de l'évaluation et les algorithmes des règles.

## Sommaire

- [Compilation et lancement](#compilation-et-lancement)
- [Modes de jeu](#modes-de-jeu)
- [Règles implémentées](#règles-implémentées)
- [Architecture de l'IA](#architecture-de-lia)
- [Interface graphique](#interface-graphique)
- [Bonus](#bonus)
- [Tests et CI](#tests-et-ci)
- [Performances](#performances)
- [Arborescence](#arborescence)
- [Licence](#licence)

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

Le binaire s'appelle **`Gomoku`** (`[[bin]]` dans `Cargo.toml`). Le Makefile ne recompile que si un fichier de `src/`, `Cargo.toml` ou `Cargo.lock` a changé, et respecte `CARGO_TARGET_DIR`. Le profil release active `opt-level = 3`, `lto = true` et `codegen-units = 1`.

Dépendances (`Cargo.toml`) :

| Crate | Usage |
|---|---|
| `eframe 0.31` | Fenêtre et interface (egui est réexporté par `eframe::egui`, ce n'est pas une dépendance directe) |
| `rand 0.8` | Clés Zobrist aléatoires ; parties aléatoires dans les tests |
| `serde` (derive) / `serde_json` | Sauvegarde et chargement des parties en JSON |

Il n'y a **ni `rayon` ni parallélisme** dans la recherche. La feature cargo `debug` (`cargo run --release --features debug`) affiche sur stderr une ligne par recherche : profondeur, temps, nœuds, hits TT.

---

## Modes de jeu

On choisit le mode dans le panneau de droite. Changer de mode relance une partie. Sur le plateau, **Noir pose toujours la première pierre** (les ouvertures Swap/Swap2 changent seulement quel joueur a quelle couleur).

| Mode | Description |
|---|---|
| **Human vs AI (AI = White)** | Mode par défaut au lancement. L'humain est le premier joueur (Noir en Standard/Pro) et l'IA répond automatiquement. |
| **Human vs AI (AI = Black)** | L'IA est le premier joueur et ouvre la partie. |
| **Human vs Human** (hotseat) | Deux joueurs sur la même machine. Après chaque coup, une IA de suggestion (profondeur max 8, 200 ms) propose un coup au joueur suivant, affiché sur le plateau par un `?` semi-transparent. |
| **AI vs AI** | Deux instances d'IA indépendantes jouent l'une contre l'autre, avec les contrôles du mode spectateur (pause, pas à pas, délai). |

---

## Règles implémentées

Le code des règles est dans `src/board.rs` (pose, captures, hash) et `src/rules.rs` (validité des coups, victoire).

### Victoire

- **Alignement** : 5 pierres consécutives ou plus, horizontalement, verticalement ou en diagonale, sous réserve de la règle de capture en fin de partie.
- **Captures** : 5 paires capturées (10 pierres) donnent la victoire immédiatement.
- **Nulle** : le joueur au trait n'a plus aucun coup légal, sans vainqueur. Le test est fait par `Game` après chaque action (coup humain ou de l'IA, annuler / rétablir, chargement), donc une sauvegarde d'une partie nulle se recharge nulle. En pratique, cela veut dire **plateau plein** : la dernière case vide (ordre de lecture) est toujours légale, car un double-trois demande une case vide de chaque côté de la pierre sur deux lignes (voir `docs/DEFENSE.md`, 3.3). Le message indique la raison (« Draw: the board is full »).

### Captures

- Poser une pierre qui encadre **exactement deux** pierres adverses (`X O O X`) les retire du plateau, dans les 8 directions. Un seul coup peut capturer plusieurs paires.
- Une pierre seule ou 3 pierres adverses ou plus ne sont pas capturables.
- **On peut jouer dans une position encadrée sans être capturé** : si l'on pose soi-même la pierre qui forme `X O O X` (on est `O`), rien n'est capturé. Seules les captures faites *par* le joueur qui pose sont cherchées (`Board::capture_mask`). C'est ce que dit le sujet.

### Règle de capture en fin de partie

Un alignement de 5 ne gagne que si l'adversaire ne peut pas le casser en capturant une paire au coup suivant, ni, s'il a déjà 4 paires, capturer **n'importe quelle** paire du joueur aligné (sa 5ᵉ paire le ferait gagner par capture).

- **Dans la GUI** (`check_victory`) : si une pierre de l'alignement est capturable et que la retirer casse l'alignement, la partie continue. L'adversaire doit **jouer** la capture. S'il la joue et que c'est sa 5ᵉ paire (il en avait déjà 4), il gagne par capture. S'il joue autre chose, l'alignement est toujours là et gagne au coup suivant. **On n'accorde jamais la victoire à l'adversaire à 4 paires tant que la capture n'est pas jouée.** Si l'adversaire a 4 paires et qu'une paire du joueur aligné est capturable ailleurs sur le plateau, la partie continue aussi, même si l'alignement est incassable.
- **Dans la recherche** (`check_victory_fast`) : un 5 formé par le dernier coup ne gagne que s'il contient 5 pierres consécutives non capturables, et que l'adversaire n'a pas 4 paires avec une paire à capturer ailleurs. Sinon la recherche continue : au nœud suivant, seules les captures qui cassent le 5 (ou qui font la 5ᵉ paire) sont générées ; si le 5 est encore là au coup d'après (`prev_move`), il gagne.

### Double-trois interdit, double-quatre légal

- Un **free-three** est un trois qui, s'il n'est pas bloqué, devient un quatre ouvert `_XXXX_`. On le détecte avec 4 motifs de 6 cases : `__XXX_`, `_XXX__`, `_X_XX_`, `_XX_X_` (constante `FREE_THREES` dans `src/board.rs`).
- Un coup est interdit s'il crée **deux free-threes dans deux directions différentes**. Seules les fenêtres de 6 cases **qui contiennent la pierre jouée** sont testées : un free-three déjà présent ailleurs sur la ligne ne compte pas. L'algorithme est détaillé dans [`docs/DEFENSE.md`](docs/DEFENSE.md#3-détection-du-double-trois).
- **Exception** : un coup qui capture une paire est toujours légal, même s'il forme un double-trois.
- **Exception** : un coup qui aligne **5 pierres ou plus** est toujours légal, même s'il forme aussi un double-trois. Le sujet ne tranche pas ce cas ; on choisit l'interprétation la plus répandue : la victoire prime. L'interdiction du double-trois empêche de créer une menace imparable, alors qu'un 5 est déjà la fin de la partie. Le 5 reste soumis à la règle de capture en fin de partie. L'IA (génération de coups) applique la même règle : elle joue ce coup pour gagner et le bloque chez l'adversaire.
- Le sujet n'interdit que le double-trois : **le double-quatre et le quatre-trois sont légaux**.

---

## Architecture de l'IA

Le code est dans `src/ai/`. L'explication détaillée, avec tous les poids, est dans [`docs/DEFENSE.md`](docs/DEFENSE.md).

| Fichier | Rôle |
|---|---|
| `minimax.rs` | `MinimaxAI` : approfondissement itératif, fenêtres d'aspiration, alpha-bêta en PVS, null-move pruning, coup TT en premier, killer moves, history heuristic, quiescence, drapeau d'abandon |
| `transposition.rs` | Table de transposition de 2²⁰ entrées de 24 octets (≈ 24 Mo), allouée au premier usage, avec génération (âge) pour le remplacement |
| `move_gen.rs` | Génération des coups en une passe : sondes par case sur des masques de bits, ensembles prioritaires, largeur des coups calmes (10 à la racine, 8 en dessous) |
| `lines.rs` | Masques de bits par ligne (`u32` par couleur, direction et ligne) : lecture en un décalage des 11 cases autour d'une case, captures, free-three, score rapide |
| `move_gen_reference.rs` | Ancien générateur, gardé tel quel comme oracle de test (compilé seulement en test) |
| `heuristic/patterns.rs` | Évaluation d'une ligne entière en masques de bits : score positionnel par fenêtres de 5, classe de menace par ligne (cinq, quatre ouvert, quatre, trois ouvert) |
| `heuristic/eval.rs` | `evaluate_position` : combinaison des menaces selon le joueur au trait, captures, échelle des scores |
| `heuristic/cache.rs` | Caches incrémentaux (score positionnel, menaces, pierres capturables) mis à jour par `make_move_with_caches` |

La recherche en bref :

- **Approfondissement itératif** de la profondeur 1 à `max_depth` (15 pour l'IA de jeu) avec un budget de **450 ms**. On ne commence pas une nouvelle profondeur s'il reste moins de **50 ms**. Une profondeur interrompue est abandonnée : on garde le coup de la dernière profondeur **terminée**.
- **Alpha-bêta en PVS** (fenêtre nulle puis re-recherche) et **fenêtres d'aspiration** (±50, doublées jusqu'à 2000 puis fenêtre complète).
- **Table de transposition** : deux hash Zobrist 64 bits indépendants (index + vérification), qui incluent les **compteurs de captures**. La clé est modifiée par un XOR constant quand l'IA cherche pour Blanc, pour qu'une même instance utilisée pour les deux couleurs ne relise jamais une entrée écrite pour l'autre. Un nœud dont la recherche a été coupée par le temps n'est **jamais stocké** (drapeau `aborted`). La table n'est pas vidée entre deux coups ; un compteur de génération fait remplacer en priorité les entrées anciennes. Un gain forcé vaut `WIN_SCORE − ply` (distance à la racine : le gain le plus rapide est préféré) et est stocké dans la table en distance au nœud, puis reconverti à la lecture, pour garder le même sens à tous les plis et d'un coup à l'autre.
- **Ordre des coups** : le coup de la TT est cherché **avant** de générer les autres (une coupure dessus évite la génération), puis 2 killer moves, puis le reste trié par history heuristic.
- **Null-move pruning** (R = 2) et **quiescence** (3 plis au plus, captures et quatres, 5 meilleurs coups).
- **Génération de coups** en une passe : cases vides à distance ≤ 2 d'une pierre, coups illégaux jamais générés. Ensembles par priorité : casser un 5 adverse cassable, gagner tout de suite (un 5 cassable, ou contré par une 5ᵉ paire adverse, n'est pas exclusif), bloquer un gain adverse (en occupant la case ou par une capture qui casse la ligne), quatres (les siens et ceux de l'adversaire), ses 5 meilleurs trois, sinon les meilleurs coups calmes : **10 à la racine, 8 en dessous**. Cette réduction de largeur est ce qui permet d'atteindre la profondeur 10 obligatoire ; les coups forcés ne sont jamais coupés.
- **Heuristique** évaluée ligne par ligne et du point de vue du **joueur au trait** : une menace n'a pas la même valeur selon qui joue. Échelle : 1 000 000 (5 incassable ou 5 paires), 500 000 (gain au prochain coup), 400 000 (menace imparable, dont un 5 adverse cassable : il faut le casser avant de jouer ses propres quatres), 60 000 (menace gagnante au tempo), puis termes statiques (menaces à parer, captures, score positionnel). Les scores sont maintenus **incrémentalement** : seules les lignes qui passent par une case modifiée sont réévaluées.

---

## Interface graphique

La fenêtre fait 900×650 au départ (800×600 au minimum). Le plateau est à gauche et le panneau d'informations à droite.

L'IA ne calcule **jamais dans le thread de l'interface** : chaque recherche part dans un thread (`gui/ai_worker.rs`) qui rend l'IA et le résultat par un canal. L'interface reste fluide et se redessine environ toutes les 16 ms pendant la réflexion. Un numéro de génération rend obsolète une recherche lancée avant un changement de partie (nouvelle partie, undo, chargement, changement de mode) : son résultat est ignoré.

**Plateau**
- **Clic gauche** sur une intersection : poser une pierre. Un coup illégal (case occupée, double-trois, contrainte d'ouverture) affiche un message dans le panneau.
- Le dernier coup est marqué d'un point rouge.
- En mode hotseat, le coup suggéré est affiché par un `?` semi-transparent.
- En ouverture Pro, la zone interdite pour la 2ᵉ pierre noire est encadrée en rouge.

**Raccourcis clavier** : **Ctrl+Z** annuler, **Ctrl+Y** ou **Ctrl+Shift+Z** rétablir (désactivés quand un champ texte a le focus).

**Panneau de droite**
- Joueur au trait (ou vainqueur en fin de partie).
- **Captures** : barre `n/5 pairs` pour chaque joueur.
- **AI Timer**, **toujours visible** : pendant une recherche, le temps écoulé **en direct** avec « Thinking… » (ou « Suggesting… » pour la suggestion) ; sinon la durée du dernier calcul. Vert sous 300 ms, orange jusqu'à 500 ms, rouge au-delà. En dessous : profondeur atteinte, nœuds, évaluation, numéro du coup.
- **Advantage** : courbe de l'évaluation au fil de la partie. **AI Time / move** : historique des temps, avec un repère à 500 ms.
- **Debug mode** (case à cocher) : score heuristique de chaque joueur, avantage, trois ouverts, quatres ouverts et quatres fermés de chaque joueur (une classe de menace par ligne), coup suggéré en coordonnées `A1`–`T19` (sans la lettre I).
- Undo/Redo, mode spectateur, difficulté, règle d'ouverture, mode de jeu, **New Game**, sauvegarde/chargement.
- **Demo positions** : une position de démonstration par règle, chargée en un clic (voir ci-dessous).

### Positions de démonstration (soutenance)

La section **Demo positions** du panneau liste une position par règle à montrer. Un clic charge la position et le mode de jeu adapté (Humain vs Humain pour les règles, Humain vs IA avec l'IA en Blanc pour les blocages). Le nom et la consigne (le coup à jouer) restent affichés en haut du panneau tant que la position est en cours ; la consigne est aussi en info-bulle sur chaque bouton.

| Position | Coup à jouer | Ce qu'on montre |
|---|---|---|
| Captures: single and multiple | Noir G16, puis (après un coup blanc) N7 | Capture d'une paire, puis de 3 paires en un seul coup |
| X O _ X: no self-capture | Blanc K10 | Jouer dans une tenaille est légal et ne capture rien |
| Win by 10 captures | Noir N10 | Noir a 4 paires : la 5ᵉ gagne |
| Endgame capture: breakable five | Noir K10, puis Blanc H11 | Le 5 n'est pas gagnant tant qu'il est cassable ; la capture le casse. Si Blanc joue ailleurs, Noir gagne |
| Endgame capture: opponent at 4 pairs | Noir K10, puis Blanc H11 | Blanc a 4 paires : casser le 5 est sa 5ᵉ paire, Blanc gagne |
| Double-three (forbidden) | Noir M10 | Deux free-threes (rangée `J10 _ L10 M10` + diagonale) : coup refusé |
| Double-three blocked (legal) | Noir M10 | Même forme, la pierre blanche P13 bloque la diagonale : coup légal |
| Double-three by capture (legal) | Noir K10 | Double-trois (les deux diagonales) mais le coup capture L10-M10 : légal |
| Three blocked by the edge | Noir F17 | Le trois vertical collé au bord n'est pas un free-three : légal |
| Three blocked by a stone | Noir K10 | Le trois diagonal bloqué par J11 n'est pas un free-three : légal |
| AI blocks a four | Noir L10 | L'IA doit fermer le quatre en M10 |
| AI blocks an open three | Noir L10 | L'IA doit bloquer le trois ouvert en H10 ou M10 |

Les positions sont des sauvegardes JSON ordinaires (même format que *Save / Load*, avec deux champs en plus, `name` et `description`) dans `positions/`. Elles sont **embarquées dans le binaire** (`include_str!`, `gui/demos.rs`), donc `./Gomoku` fonctionne depuis n'importe quel dossier. Une sauvegarde étant une liste de coups rejoués depuis le plateau vide, quelques pierres isolées sur les bords servent seulement à donner le trait au bon joueur. Chaque position est testée (`gui/demos.rs`) : elle se charge, et le coup indiqué capture / est refusé / gagne / est bloqué par l'IA comme décrit.

---

## Bonus

Tout est dans `src/gui/`.

**Annuler / rétablir** (boutons *Undo* / *Redo*, Ctrl+Z / Ctrl+Y)
- L'historique complet des actions (pierres et choix de couleur des ouvertures swap) est gardé dans `gui/game.rs`. Annuler reconstruit la position en rejouant les actions depuis le plateau vide, ce qui ne dépend que de `Board::make_move` et de `rules`.
- En Humain vs IA, annuler revient au tour précédent de l'humain (en général 2 demi-coups). En IA vs IA, annuler ou rétablir met la partie en pause.
- Les courbes (avantage, temps par coup) sont recalculées depuis l'historique.
- Annuler pendant que l'IA réfléchit est sans risque : la recherche en cours devient obsolète et son résultat est ignoré.

**Difficulté** (section *Difficulty*)
- Curseurs *max depth* (1 à 30) et *time (ms)*, appliqués aux IA de jeu à partir du coup suivant. Par défaut : 15 et 450 ms.
- Le temps va de **100 à 500 ms** (limite obligatoire du sujet). Il faut cocher *Allow > 500 ms* pour aller jusqu'à 10 s, avec un avertissement. En dessous d'environ 50 ms, la marge de sécurité empêcherait toute itération, d'où le minimum de 100 ms.

**Sauvegarde / chargement JSON** (section *Save / Load*)
- Le fichier (par défaut `gomoku_save.json`, chemin modifiable) contient le mode, la règle d'ouverture et la liste des actions :
  ```json
  {"format": "gomoku-save", "version": 1, "mode": "HumanVsAiWhite", "opening": "Swap2",
   "actions": [{"Move": {"x": 9, "y": 9}}, {"Choose": "TakeBlack"}]}
  ```
- Au chargement, les actions sont rejouées et validées une par une. Un fichier absent, trop gros (> 1 Mo), mal formé ou contenant un coup illégal affiche un message d'erreur et la partie en cours n'est pas modifiée. Le chargement ne panique jamais.

**Règles d'ouverture** (liste *Opening rule*, prise en compte à la nouvelle partie)
- **Standard** : aucune contrainte.
- **Pro** : la 1ʳᵉ pierre noire au centre, la 2ᵉ pierre noire (3ᵉ pierre de la partie) à au moins 3 intersections du centre, donc hors du carré central 5×5. Blanc n'a pas de contrainte. Si l'IA propose un coup refusé, elle joue le meilleur coup légal selon une évaluation statique à 1 coup.
- **Swap** : le joueur 1 pose 3 pierres (noire, blanche, noire), puis le joueur 2 choisit sa couleur. La partie reprend avec Blanc.
- **Swap2** : comme Swap, mais le joueur 2 peut aussi poser 2 pierres de plus (blanche, noire) et laisser le joueur 1 choisir.
- Quand l'IA est le joueur 1, elle pose une ouverture fixe près du centre. Quand elle doit choisir, elle prend la couleur que l'heuristique favorise. Elle ne choisit jamais « poser 2 pierres ».

**Spectateur IA vs IA**
- Pause / reprise, *Step* (une action pendant la pause) et délai entre deux coups (0 à 3 s).
- Liste des derniers coups de l'IA avec l'évaluation, la profondeur atteinte et le temps.

---

## Tests et CI

```bash
cargo test                                          # tous les tests non ignorés
cargo test --all-targets --all-features             # comme la CI
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings

# Benchmarks : tests #[ignore], à lancer en release sur une machine au repos
cargo test --release bench_100_moves_min_depth_10 -- --ignored --nocapture
cargo test --release bench_100_moves_average -- --ignored --nocapture
cargo test --release audit_selfplay_depth -- --ignored --nocapture
cargo test --release bench_fixed_depth_nodes_per_second -- --ignored --nocapture

# Robustesse : 40 parties IA vs IA complètes (test #[ignore], ≈ 1 min en release)
cargo test --release ai_vs_ai_many_games -- --ignored --nocapture
# Test de non-régression du bug de légalité qu'il a trouvé, corrigé depuis (non ignoré)
cargo test priority_moves_are_legal_for_the_side_to_move

# Exemple a/b du double-trois de l'annexe du sujet (non ignoré)
cargo test annex_example
```

- `src/tests.rs` : plateau, captures, victoires, double-trois, règle de fin de partie, hash Zobrist, coups gagnants et blocages de l'IA.
- `src/rules_tests.rs` : captures dans les 8 directions (et les 8 à la fois), pas de capture pour 1 ou 3+ pierres, coup joué dans une tenaille sans être capturé, victoire par 10 pierres via de vrais coups, règle de fin de partie dans les 4 directions (incassable, cassable, adversaire à 4 paires), toutes les formes et positions de free-three, formes bloquées, `O_XXX_O`, bords et coins, free-three préexistant ignoré, exception de capture, coup qui aligne 5 et fait un double-trois légal (#38), double-quatre légal, `make_move` / `undo_move` qui restaurent exactement l'état sur des parties aléatoires.
- `src/ai_tests.rs` : propriétés de l'heuristique (symétrie des couleurs, effet du joueur au trait, ordre des formes, double menace > menace simple, captures monotones), coups gagnants et quatres aux deux bouts d'une ligne dans les 4 directions, IA contre joueur aléatoire (l'IA doit gagner toutes les parties), benchmarks 100 coups.
- `src/ai/heuristic/tests.rs` : antisymétrie, tempo (un trois ouvert vaut plus pour le joueur au trait, quatre au trait = gain), 5 réel au-dessus de toute menace, 5 cassable non gagnant, un quatre ne gagne pas face à un 5 adverse à casser et la 5ᵉ paire bat un 5 incassable (#49), positions tactiques (gain en 1 sur quatre troué, blocage, 5ᵉ paire, quatre-trois).
- `src/audit_tests.rs` : tests de régression de l'audit (caches exacts après captures sur des parties aléatoires, bords du plateau, #7, double-trois, double-quatre) et deux benchmarks ignorés.
- Tests d'équivalence : `move_gen.rs` et `lines.rs` vérifient sur des positions aléatoires que le générateur optimisé renvoie **exactement** les mêmes coups, dans le même ordre, que `move_gen_reference.rs`, et que la légalité par masques égale l'implémentation de référence.
- `src/gui/` a ses propres tests sans affichage : undo/redo, JSON (aller-retour et fichiers invalides), règles d'ouverture et machine à états Swap/Swap2, worker (résultats obsolètes, IA toujours rendue), réglages et pause du spectateur.
- **Pas de `cargo bench` / criterion** : le crate est un binaire seul. Les benchmarks sont des tests `#[ignore]` qui dépendent de la machine.

La CI GitHub Actions (`.github/workflows/ci.yml`) tourne sur chaque PR et chaque push vers `main`, avec `RUSTFLAGS=-D warnings` : rustfmt, clippy, `cargo test --all-targets --all-features` et `make` (plus la présence de `./Gomoku`).

---

## Performances

Mesure du 23/09/2026 sur `main` (commit `2de71b1`), machine de développement (AMD EPYC 9354P, 2 vCPU), build release :

```bash
cargo test --release bench_100_moves_min_depth_10 -- --ignored --nocapture
```

Le benchmark fait jouer l'IA contre elle-même avec les réglages de la GUI (profondeur max 15, 450 ms) pendant 100 coups, en recommençant une partie quand elle se termine, et mesure chaque appel à `get_best_move`.

| Mesure | `bench_100_moves_min_depth_10` (100 coups, 3 parties) | `audit_selfplay_depth` (30 coups) |
|---|---|---|
| Profondeur terminée minimale | **10** | **10** |
| Profondeur moyenne | 14,4 | 14,3 |
| Temps moyen par coup | **183 ms** | 303 ms |
| Temps maximal | 451 ms | 451 ms |
| Vitesse | ≈ 353 000 nœuds/s | ≈ 364 000 nœuds/s |

Nouvelle mesure du 24/12/2026 sur un portable (AMD Ryzen 5 7520U), avec `bench_100_moves_min_depth_10` (100 coups, 4 parties) : profondeur minimale 10, moyenne 14,1, temps moyen 210 ms, maximum 451 ms, ≈ 393 000 nœuds/s.

Lecture : en ouverture (premiers coups de chaque partie), la recherche utilise tout le budget de 450 ms et termine les profondeurs 10 à 12. Ensuite les coups forcés réduisent le branchement et la recherche atteint le plafond `max_depth = 15` bien avant la fin du budget, d'où la moyenne basse. Commande d'audit : `cargo test --release audit_selfplay_depth -- --ignored --nocapture` (30 coups d'une seule partie).

Le temps par coup est borné par construction : pas de nouvelle profondeur s'il reste moins de 50 ms sur les 450, et une profondeur interrompue est abandonnée. Les chiffres dépendent de la machine : les remesurer sur la machine de soutenance avec la commande ci-dessus. En partie, `cargo run --release --features debug` affiche une ligne par coup sur stderr (`Depth | Time | Nodes | TT hits`).

---

## Arborescence

```
src/
├── main.rs                  # Point d'entrée : ouvre la fenêtre eframe
├── board.rs                 # Plateau, pose/retrait, captures, Zobrist (pierres + captures), make/undo
├── rules.rs                 # Validité (double-trois), victoire, règle de capture en fin de partie
├── tests.rs                 # Tests unitaires généraux
├── rules_tests.rs           # Couverture des règles
├── ai_tests.rs              # Heuristique, génération de coups, IA vs aléatoire, benchmarks 100 coups
├── audit_tests.rs           # Tests de régression de l'audit, benchmarks ignorés
├── ai/
│   ├── mod.rs
│   ├── minimax.rs           # ID, aspiration, alpha-bêta/PVS, null-move, killers, history, quiescence
│   ├── transposition.rs     # Table de transposition (1 M entrées, génération)
│   ├── move_gen.rs          # Génération de coups en une passe, largeur 10 / 8
│   ├── lines.rs             # Masques de bits par ligne pour la génération de coups
│   ├── move_gen_reference.rs# Ancien générateur, oracle de test
│   └── heuristic/
│       ├── mod.rs
│       ├── patterns.rs      # Évaluation d'une ligne : score positionnel + classe de menace
│       ├── eval.rs          # evaluate_position (joueur au trait), échelle des scores
│       ├── cache.rs         # Caches incrémentaux, make_move_with_caches
│       └── tests.rs         # Tests de l'heuristique
└── gui/
    ├── mod.rs               # GomokuApp (état), GameMode, réglages IA, spectateur
    ├── app.rs               # eframe::App::update, raccourcis clavier, rafraîchissement
    ├── ai_worker.rs         # Recherche IA dans un thread, numéros de génération
    ├── game.rs              # Historique des actions, undo/redo par rejeu
    ├── game_logic.rs        # Jouer un coup, déclencher l'IA, suggestions, save/load
    ├── opening.rs           # Règles d'ouverture (Standard, Pro, Swap, Swap2)
    ├── save.rs              # Sauvegarde / chargement JSON
    ├── demos.rs             # Positions de démonstration (positions/*.json embarqués)
    ├── board_renderer.rs    # Dessin du plateau, clics
    └── sidebar.rs           # Panneau latéral (timer, captures, courbes, debug, modes, bonus)
```

`positions/` contient les positions de démonstration (JSON, embarquées à la compilation).

## Licence

Projet distribué sous licence MIT, voir [`LICENSE`](LICENSE).
