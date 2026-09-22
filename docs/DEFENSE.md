# Préparation à la soutenance

Ce document suit le code de `main`, avec les fichiers et les constantes. Les limites connues sont indiquées avec leur issue. Il faut pouvoir les expliquer aussi, pas seulement les points forts.

Sommaire :
1. [Minimax et alpha-bêta](#1-minimax-et-alpha-bêta)
2. [Heuristique](#2-heuristique)
3. [Détection du double-trois](#3-détection-du-double-trois)
4. [Captures et règle de fin de partie](#4-captures-et-règle-de-fin-de-partie)
5. [Performance](#5-performance)
6. [Questions probables](#6-questions-probables)

---

## 1. Minimax et alpha-bêta

### 1.1 Principe

L'arbre de jeu a une position par nœud et un coup légal par arête. Minimax suppose que les deux joueurs jouent au mieux :
- aux nœuds **Max** (l'IA joue), on prend le fils de score maximal ;
- aux nœuds **Min** (l'adversaire joue), on prend le fils de score minimal ;
- aux feuilles (profondeur 0 ou partie terminée), on applique l'heuristique.

Dans le code, les scores sont toujours donnés **du point de vue de l'IA** (`ai_player`). `is_maximizing` vaut vrai quand c'est à l'IA de jouer (`src/ai/minimax.rs`, `fn minimax`).

### 1.2 Élagage alpha-bêta

- `alpha` est le meilleur score déjà garanti pour Max sur le chemin courant, `beta` celui garanti pour Min.
- Dans un nœud Max, si un fils donne `v ≥ beta`, Min ne laissera jamais la partie arriver ici. On arrête d'explorer les frères (**coupure bêta**). Même chose côté Min avec `v ≤ alpha`.
- Le résultat est **identique** à celui de minimax, parce qu'on ne coupe que des branches qui ne changent pas la valeur à la racine. On gagne seulement en nombre de nœuds.
- Avec un ordre de coups parfait, on explore environ `b^(d/2)` nœuds au lieu de `b^d`. On peut donc chercher à peu près deux fois plus profond pour le même coût. **L'ordre des coups est donc essentiel** (voir 1.4).

### 1.3 Déroulement d'une recherche (`MinimaxAI::get_best_move`)

1. On clone le plateau et on initialise les trois caches de l'heuristique (`init_score_cache`, `init_capturable_cache`, `init_threat_cache`).
2. On génère les coups racine avec `get_priority_moves` (voir 1.5).
3. **Approfondissement itératif** (`iterative_deepening`) : on cherche aux profondeurs 1, 2, …, `max_depth` (15).
   - On ne commence pas une nouvelle profondeur s'il reste moins de 50 ms sur le budget `time_limit_ms` (450 ms).
   - Si le temps expire pendant une profondeur, son résultat est **abandonné** : on garde le meilleur coup de la dernière profondeur terminée.
   - Le meilleur coup de la profondeur `d` est placé en tête pour la profondeur `d+1`.
   - Pourquoi c'est intéressant : chaque profondeur coûte à peu près le facteur de branchement fois la précédente, donc refaire les profondeurs faibles coûte peu. En échange, on obtient une réponse à tout moment et un bon ordre de coups (coup précédent en tête, TT remplie, killers et history à jour).
4. **Fenêtres d'aspiration** : à partir de la profondeur 2, on cherche dans `[s−50, s+50]` autour du score précédent `s`. Si le score sort de la fenêtre, on double la marge du côté concerné. Au-delà de 2000, on repasse en fenêtre complète (`ASPIRATION_INIT_DELTA`, `ASPIRATION_MAX_DELTA`).

### 1.4 Dans chaque nœud (`fn minimax`)

Dans l'ordre :

1. **Timeout** : on renvoie l'évaluation statique.
2. **Victoire** (`check_victory_fast`, qui ne regarde que les lignes passant par le dernier coup et le compteur de captures) : on renvoie `±(i32::MAX/2 + depth)`. Le `+ depth` fait préférer la victoire la plus rapide et la défaite la plus lointaine. On utilise `i32::MAX/2` plutôt que `i32::MAX` pour éviter les débordements.
3. **Profondeur 0** : on passe à la **recherche de quiescence**.
4. **Table de transposition** : si la position est connue à une profondeur au moins égale et que la borne stockée suffit (exacte, inférieure ≥ beta, supérieure ≤ alpha), on renvoie la valeur stockée.
5. **Null-move pruning** (R = 2, si `depth > 2`) : on laisse le joueur passer son tour et on cherche à profondeur `depth − 3` avec une fenêtre nulle. Si le résultat coupe quand même, la position est assez forte pour couper sans chercher plus loin. Pour ne pas confondre les positions, le hash est modifié par XOR avec une constante le temps de cette recherche.
6. **Génération des coups** (`get_priority_moves`), puis **ordre** :
   1. le meilleur coup stocké dans la TT pour cette position ;
   2. les 2 **killer moves** de cette profondeur (coups qui ont causé une coupure ailleurs au même niveau) ;
   3. les autres coups, triés par **history heuristic** (`history[joueur][x][y] += depth²` à chaque coupure).
7. **PVS (Principal Variation Search)** : le premier coup est cherché avec la fenêtre complète. Les suivants le sont avec une fenêtre nulle (`[alpha, alpha+1]`), qui sert seulement à prouver qu'ils sont moins bons. Si la preuve échoue (`alpha < v < beta`), on refait la recherche avec la fenêtre complète.
8. **Stockage TT** : on enregistre la valeur, la profondeur, le type de borne (exacte si `alpha < v < beta` d'origine, sinon inférieure ou supérieure) et le meilleur coup.

**Quiescence** (`quiescence_search`, 3 plis au plus) : à la profondeur 0, évaluer une position en plein échange tactique donne un score trompeur (**effet d'horizon**). On part de l'évaluation statique (*stand pat*), puis on n'explore que les **coups tactiques** : captures et coups formant un quatre (`get_tactical_moves`), limités aux 5 meilleurs.

### 1.5 Génération des coups (`src/ai/move_gen.rs`)

On ne considère que les cases vides à **distance ≤ 2** d'une pierre (`find_nearby_moves(2)`), ce qui réduit fortement le facteur de branchement. `get_priority_moves` renvoie **le premier ensemble non vide** dans cet ordre :

| Priorité | Ensemble | Justification |
|---|---|---|
| 1 | Coups gagnants (5 alignés ou 5ᵉ paire) | Pas besoin de chercher plus loin |
| 2 | Cases qui bloquent un coup gagnant adverse | Coups forcés |
| 3 | Mes quatres ∪ quatres adverses (fenêtre de 5 avec 4 pierres, formes trouées `XX_XX` comprises) | Menaces forcées dans les deux sens |
| 4 | Mes trois (les 5 meilleurs selon le score tactique) | Mettre l'initiative en premier |
| 5 | Sinon : tous les candidats légaux, triés par score tactique, **les 10 meilleurs** (`MAX_CANDIDATES`) | Limite le branchement |

Score tactique d'un coup (`score_move_tactically`) : `quick_move_score / 10`, + 1 000 000 si le coup gagne, + 5 000 par pierre capturée, + 50 000 par direction où il forme un quatre et + 2 000 par direction où il forme un trois.

Un coup illégal (double-trois) n'est jamais généré. `is_valid_move` est coûteux (clone du plateau), donc on l'appelle **après** le filtre rapide.

---

## 2. Heuristique

Code : `src/ai/heuristic/`. `evaluate_position(board, player)` renvoie un score du point de vue de `player`.

### 2.1 Formule

```
score = motifs(moi) − 1,2 × motifs(adv)
      + captures(moi) − captures(adv)
      + 400 × ⌊capturables(adv)/2⌋ − 400 × ⌊capturables(moi)/2⌋
      − (80 000 × quatres_ouverts(adv) + 25 000 × quatres_fermés(adv) + 6 000 × trois_ouverts(adv))
      + double_menace(moi) − double_menace(adv)
```

Le facteur **1,2** sur l'adversaire et la pénalité défensive rendent l'IA plutôt **défensive** : une menace adverse compte plus qu'une menace équivalente de l'IA. Au Gomoku, un quatre ouvert non bloqué perd la partie, alors qu'une attaque peut attendre un coup.

### 2.2 Motifs d'alignement (`patterns.rs`)

- On examine **toutes les fenêtres de 5 cases** du plateau dans les 4 directions.
- Chaque fenêtre est codée en base 3 (0 = vide, 1 = moi, 2 = adversaire), soit un indice entre 0 et 242. Son score est lu dans une **table précalculée de 243 entrées** (`PATTERN_TABLE`, initialisée une fois via `OnceLock`).
- Une fenêtre qui contient une pierre adverse vaut 0, car on ne peut plus y faire 5.
- Sinon, on prend la plus longue suite consécutive de mes pierres. Ses extrémités sont « ouvertes » si elles restent dans la fenêtre.

| Suite dans la fenêtre | Score |
|---|---|
| 5 | `SCORE_FIVE` = 100 000 (ramené à 50 000 si une des pierres est capturable) |
| 4 | 25 000 |
| 3, deux côtés ouverts | `SCORE_THREE_OPEN` = 5 000 |
| 3, un côté ouvert | `SCORE_THREE_CLOSED` = 200 |
| 2, deux côtés ouverts | `SCORE_TWO_OPEN` = 100 |
| 2, un côté ouvert | `SCORE_TWO_CLOSED` = 10 |

Les scores croissent de façon exponentielle avec la longueur. Une pierre appartient à plusieurs fenêtres qui se chevauchent : un alignement est donc compté plusieurs fois, ce qui renforce naturellement les formes longues et centrales.

### 2.3 Captures

`capture_pair_score(paires)` : 0 → 0, 1 → 300, 2 → 900, 3 → 2 500, 4 → 8 000, ≥ 5 → 100 000. La courbe est convexe parce que chaque paire rapproche de la victoire par capture, et que la 4ᵉ paire est une menace directe.

**Pierres capturables** (`is_capturable`) : une pierre est capturable si elle fait partie d'une paire `X X` avec une pierre adverse d'un côté et une case vide de l'autre. On donne 400 par paire adverse exposée et on retire 400 par paire de l'IA exposée.

### 2.4 Menaces et doubles menaces (`cache.rs`, `eval.rs`)

`count_threats` compte les **suites consécutives** : quatre ouvert (2 extrémités libres), quatre fermé (1) et trois ouvert (2).

Bonus de double menace (`double_threat_bonus`, le premier cas applicable) :

| Situation | Bonus |
|---|---|
| ≥ 2 quatres ouverts | 120 000 |
| 1 quatre ouvert + (1 quatre fermé ou 1 trois ouvert) | 90 000 |
| ≥ 2 trois ouverts | 55 000 |
| 1 trois ouvert + 1 quatre fermé | 28 000 |

Une double menace ne se pare qu'une fois : c'est en pratique une victoire forcée, d'où des bonus proches de `SCORE_FIVE`.

### 2.5 Score rapide pour l'ordre des coups (`quick_move_score`)

`attaque + 0,9 × défense + (20 − distance de Manhattan au centre) × 10`. Pour chaque direction, on compte la suite que formerait la pierre posée et ses extrémités libres, et on lui donne un score avec les constantes `SCORE_*` (5 ou plus = 1 000 000, 4 ouvert = 50 000, 4 fermé = 8 000, 3 ouvert = 5 000, 3 fermé = 200, 2 ouvert = 100, 2 fermé = 10). La défense compte les mêmes motifs pour l'adversaire, pour trouver les cases qui bloquent.

### 2.6 Évaluation incrémentale

Réévaluer 4 × ~300 fenêtres à chaque feuille coûterait trop cher. `make_move_with_caches` fait donc :
1. avant le coup, calcul local autour de `(x, y)` : les 20 fenêtres de 5 qui passent par la case, les pierres capturables dans un rayon de 5, les menaces sur les 4 lignes entières qui passent par la case ;
2. le coup lui-même (`make_move`) ;
3. le même calcul local après le coup, puis `cache += nouveau − ancien`.

`undo_move` restaure les caches depuis `MoveUndo`, ce qui coûte O(1).

Limite (#11) : une capture retire des pierres **hors** des lignes recalculées. Les caches de motifs et de menaces peuvent donc dériver après une capture (test `audit_cache_drift_after_capture`, ignoré).

### 2.7 Compromis à assumer

- Les menaces sont comptées sur des suites **consécutives** : un trois troué (`X_XX`) est vu par les fenêtres de motifs et par la génération de coups, mais pas par `count_threats`.
- Les échelles ne sont pas totalement cohérentes (4 ouvert à 50 000 dans `quick_move_score` contre 25 000 par fenêtre dans la table). L'heuristique ne tient pas compte du joueur au trait (#19).

---

## 3. Détection du double-trois

Code : `src/rules.rs` (`is_valid_move`, `is_double_three_move`, `count_patterns_through`), motifs dans `src/board.rs`.

### 3.1 Définition

Un **free-three** est un alignement de 3 qui peut devenir un **quatre ouvert** (`_XXXX_`) s'il n'est pas bloqué. Sur une fenêtre de 6 cases, il y a 4 formes, bordées de cases vides :

```
FREE_THREES = [
  _ _ X X X _     [0,0,1,1,1,0]
  _ X X X _ _     [0,1,1,1,0,0]
  _ X _ X X _     [0,1,0,1,1,0]
  _ X X _ X _     [0,1,1,0,1,0]
]
```

La case vide de plus dans les deux premières formes impose qu'il reste de la place pour prolonger en `_XXXX_` sans être bloqué par un bord ou une pierre adverse (`_XXX_` seul, collé à un mur, ne suffit pas). Les cases hors plateau ne correspondent jamais (`check_bounds`).

### 3.2 Algorithme (`is_valid_move`)

1. Case hors plateau ou occupée : coup illégal.
2. On clone le plateau et on pose la pierre.
3. **Exception de capture** : si la pose capture au moins une paire (`find_captures_at`), le coup est **légal**, même s'il crée un double-trois.
4. Sinon, `count_patterns_through(..., win = 6, is_free_three)` teste les 4 directions (horizontale, verticale, diagonale, anti-diagonale). Pour chacune, on cherche un motif de `FREE_THREES` à toutes les positions de départ de `pos − 6` à `pos`. La direction compte au plus 1.
5. Si **plus d'une direction** contient un free-three, c'est un double-trois : le coup est **interdit**.

Coût : 4 directions × 7 départs × 4 motifs × 6 cases, soit environ 700 lectures au pire, plus un clone du plateau. C'est pourquoi la génération de coups ne l'appelle qu'après un premier filtre.

### 3.3 Limites connues (#9)

- La fenêtre `pos−6 .. pos` inclut un départ (`pos−6`) dont le motif de 6 cases **ne contient pas** la case jouée. Plus généralement, on ne vérifie pas que le free-three passe par la pierre posée. Un free-three **déjà présent** sur la même ligne peut donc être compté comme créé par le coup (test `audit_double_three_off_by_one`, ignoré).
- Sur `main`, `is_valid_move` interdit aussi le **double-quatre** (`is_double_four_move`, motifs `FREE_FOURS`). Le sujet ne l'interdit pas : il sera autorisé par le correctif de #8. En soutenance, dire que **seul le double-trois est interdit**.

---

## 4. Captures et règle de fin de partie

### 4.1 Captures (`Board::find_captures`, `make_move`)

Pour chacune des 8 directions à partir de la pierre posée `P` : si les cases +1 et +2 sont adverses et la case +3 est à `P`, on retire les deux pierres adverses. On met à jour le hash Zobrist (XOR des pierres retirées) et le compteur de paires, puis on les enregistre dans `MoveUndo` pour pouvoir annuler.

- Exactement 2 pierres : `P O O O P` ne capture rien, parce que la case +3 est `O`.
- **Jouer dans une tenaille est sans danger** : on ne cherche que les captures faites par le joueur qui pose. Si Blanc pose en `X _ O X` pour faire `X O O X`, ses pierres restent. C'est la règle du sujet 42.

### 4.2 Victoire par capture

5 paires (10 pierres) : `check_victory` et `check_victory_fast` la testent avant les alignements.

### 4.3 Règle de fin de partie (`check_victory`)

Après chaque coup joué dans la GUI :

1. On cherche un alignement de 5 pour le joueur au trait, puis pour celui qui vient de jouer.
2. Pour l'alignement de celui qui vient de jouer, on teste chaque pierre de la ligne :
   - si elle est capturable (`is_capturable`) et que, sans elle, il n'y a plus d'alignement gagnant sur le plateau (`check_victory_simple`), la ligne peut être **cassée**.
3. Si la ligne peut être cassée :
   - si l'adversaire a déjà **4 paires**, la capture serait sa 5ᵉ et **l'adversaire gagne** ;
   - sinon **pas de victoire** : la partie continue et l'adversaire doit capturer.
4. Sinon, l'alignement gagne.

Limites (#13) :
- Dans le cas des 4 paires, la victoire est accordée sans que la capture soit jouée.
- Dans l'arbre de recherche, `check_victory_fast` ignore la règle pour gagner du temps : l'IA peut surestimer un 5 cassable.
- La table de motifs compense en partie : un 5 dont une pierre est capturable ne vaut que 50 000 au lieu de 100 000.

---

## 5. Performance

Objectif du sujet : moins de 500 ms en moyenne par coup et profondeur ≥ 10.

### 5.1 Techniques utilisées

| Technique | Où | Effet |
|---|---|---|
| Budget de temps de 450 ms, marge de 50 ms avant une nouvelle profondeur | `minimax.rs` | Le temps par coup est borné par construction. |
| Approfondissement itératif + aspiration | `minimax.rs` | Réponse disponible à tout moment, fenêtres étroites, donc plus de coupures. |
| Alpha-bêta + PVS | `minimax.rs` | Élagage. PVS profite du bon ordre des coups. |
| TT Zobrist (2²² entrées ≈ 96 Mo, double hash 64 bits) | `transposition.rs`, `board.rs` | Réutilise les positions atteintes par des ordres de coups différents, et fournit le meilleur coup pour l'ordre. |
| Killers + history | `minimax.rs` | Ordre des coups sans connaissance du jeu. |
| Null-move pruning (R = 2) | `minimax.rs` | Coupe tôt les positions nettement gagnantes. |
| Candidats à distance ≤ 2, coups forcés prioritaires, 10 candidats au plus | `move_gen.rs` | Facteur de branchement réduit : 1 à 10 au lieu de ~300. |
| Hash Zobrist incrémental (XOR) | `board.rs` | Hash en O(1) par coup. |
| Make/undo sur un seul plateau mutable | `board.rs` | Pas de clone par nœud. |
| Évaluation incrémentale + table de motifs 3⁵ | `heuristic/` | Évaluation d'une feuille en O(1) quand les caches sont valides. |
| `check_victory_fast` | `rules.rs` | Test de victoire limité aux lignes du dernier coup (≤ 20 fenêtres). |
| Profil release : `opt-level=3`, LTO, `codegen-units=1` | `Cargo.toml` | Optimisation à l'édition de liens. |

Absent : **pas de parallélisme**. `rayon` est une dépendance mais n'est pas utilisé (#18). Pas de bitboards.

### 5.2 Mesurer (ne pas citer de chiffres sans les avoir mesurés sur la machine de soutenance)

```bash
# 30 coups d'auto-jeu, affiche profondeurs, temps, moyenne, nœuds/s
cargo test --release audit_selfplay_depth -- --ignored --nocapture

# Ou en jeu : une ligne par coup sur stderr
./Gomoku 2> perf.log      # "Depth: d | Time: t ms | Nodes: n | TT hits: h (x%)"
```

Point à connaître : #10 signale que la profondeur ≥ 10 n'est **pas** atteinte en ouverture et en milieu de partie (6 à 9 plis mesurés dans l'issue). Le temps reste sous 500 ms parce que la recherche est coupée. Il faut vérifier l'état réel après les correctifs.

### 5.3 Mémoire et stabilité

- Chaque `MinimaxAI` alloue sa TT de 96 Mo. La GUI en crée 4 (jeu, IA noire, IA blanche, suggestion), soit environ 384 Mo (#15).
- Il n'y a pas de récursion non bornée : profondeur ≤ 15 + 3 plis de quiescence.
- Les tables Zobrist et de motifs sont initialisées une seule fois (`OnceLock`), sans risque entre threads.

---

## 6. Questions probables

- **Pourquoi alpha-bêta donne-t-il le même résultat que minimax ?** On ne coupe qu'une branche dont on a prouvé qu'elle ne peut pas modifier la valeur du parent : l'adversaire dispose déjà d'une meilleure option ailleurs.
- **À quoi sert l'approfondissement itératif s'il refait le travail ?** Il donne un coup disponible dès que le temps expire, et il fournit l'ordre des coups (TT, killers, history, meilleur coup précédent) qui rend la profondeur suivante beaucoup moins chère.
- **Pourquoi deux hash Zobrist ?** L'index de la TT n'utilise que 22 bits. Le hash de 64 bits détecte les collisions d'index, et le second hash indépendant réduit encore le risque de réutiliser la valeur d'une autre position.
- **Pourquoi limiter à 10 candidats ?** C'est un compromis entre profondeur et largeur. Les coups forcés (gain, blocage, quatres) passent avant et ne sont pas coupés.
- **Comment l'IA voit-elle les captures ?** Directement dans l'arbre (captures jouées par `make_move`), dans l'heuristique (paires capturées, paires exposées, 5 capturable dévalué) et dans la quiescence (les captures sont des coups tactiques).
- **Pourquoi l'IA est-elle défensive ?** Facteur 1,2 sur les motifs adverses et pénalités fixes pour les menaces adverses.
- **Que se passe-t-il si le temps expire au milieu d'une profondeur ?** Le résultat partiel est jeté et on renvoie le meilleur coup de la profondeur précédente.
