# Préparation à la soutenance

Ce document suit le code de `main`, avec les fichiers et les constantes. Il doit permettre d'expliquer chaque choix, y compris les compromis.

Sommaire :
1. [Minimax et alpha-bêta](#1-minimax-et-alpha-bêta)
2. [Heuristique](#2-heuristique)
3. [Détection du double-trois](#3-détection-du-double-trois)
4. [Captures et règle de fin de partie](#4-captures-et-règle-de-fin-de-partie)
5. [Performance](#5-performance)
6. [Interface et thread de l'IA](#6-interface-et-thread-de-lia)
7. [Questions probables](#7-questions-probables)

---

## 1. Minimax et alpha-bêta

### 1.1 Principe

L'arbre de jeu a une position par nœud et un coup légal par arête. Minimax suppose que les deux joueurs jouent au mieux :
- aux nœuds **Max** (l'IA joue), on prend le fils de score maximal ;
- aux nœuds **Min** (l'adversaire joue), on prend le fils de score minimal ;
- aux feuilles (profondeur 0 ou partie terminée), on applique l'heuristique.

Dans le code (`src/ai/minimax.rs`, `fn minimax`), la valeur d'un nœud est toujours donnée **du point de vue de l'IA** (`ai_player`), et `is_maximizing` vaut vrai quand c'est à l'IA de jouer. Ce n'est pas un negamax : Max et Min ont chacun leur branche.

### 1.2 Élagage alpha-bêta

- `alpha` est le meilleur score déjà garanti pour Max sur le chemin courant, `beta` celui garanti pour Min.
- Dans un nœud Max, si un fils donne `v ≥ beta`, Min ne laissera jamais la partie arriver ici : on arrête d'explorer les frères (**coupure bêta**). Même chose côté Min avec `v ≤ alpha`.
- Le résultat est **identique** à celui de minimax : on ne coupe que des branches dont on a prouvé qu'elles ne changent pas la valeur à la racine.
- Avec un ordre de coups parfait, on explore environ `b^(d/2)` nœuds au lieu de `b^d`, donc à peu près deux fois plus profond pour le même coût. **L'ordre des coups est essentiel** (1.5).

### 1.3 Déroulement d'une recherche (`MinimaxAI::get_best_move`)

1. On clone le plateau, on recalcule son hash et on initialise les trois caches de l'heuristique (`init_score_cache`, `init_capturable_cache`, `init_threat_cache`).
2. On choisit la clé TT de la couleur (voir 1.6) et on génère les coups racine avec `get_priority_moves` (largeur 10, voir 1.7).
3. **Approfondissement itératif** (`iterative_deepening`) : profondeurs 1, 2, …, `max_depth` (15 pour l'IA de jeu).
   - On ne commence pas une nouvelle profondeur s'il reste moins de **50 ms** sur le budget `time_limit_ms` (**450 ms**). Pourquoi 50 ms : une profondeur commencée trop tard serait de toute façon abandonnée, c'est du temps perdu ; et cela garde de la marge sous la limite de 500 ms.
   - Pendant la recherche, `check_abort` compare le temps écoulé au budget à chaque nœud. Au dépassement, le drapeau `aborted` est levé et reste levé : toute la pile remonte sans rien stocker dans la TT, et le résultat de cette profondeur est **abandonné**. On garde le coup de la dernière profondeur **terminée**.
   - Le meilleur coup de la profondeur `d` est mis en tête de la liste racine pour `d + 1`.
   - Pourquoi refaire les petites profondeurs : chaque profondeur coûte à peu près le facteur de branchement fois la précédente, donc les répéter est peu cher. En échange on a un coup à tout moment, et un bon ordre des coups (TT remplie, killers, history, meilleur coup précédent) qui rend la profondeur suivante bien moins chère.
4. **Fenêtres d'aspiration** : à partir de la profondeur 2, on cherche dans `[s − 50, s + 50]` autour du score précédent `s` (sauf score de mat). Si le résultat sort de la fenêtre, on double la marge du côté concerné et on recommence ; au-delà de 2000 on repasse en fenêtre complète (`ASPIRATION_INIT_DELTA`, `ASPIRATION_MAX_DELTA`). Une fenêtre étroite donne plus de coupures.
5. À la racine (`search_at_depth`), chaque coup est joué puis cherché avec `alpha` relevé au fur et à mesure (alpha-bêta classique, pas de fenêtre nulle à la racine).

### 1.4 Dans chaque nœud (`fn minimax`)

Dans l'ordre :

1. **Abandon** (`check_abort`) : on renvoie 0, valeur ignorée par tous les appelants puisque `aborted` est levé.
2. **Victoire** (`check_victory_fast`, voir 4.3) : `±(WIN_SCORE − ply)`, avec `WIN_SCORE = i32::MAX/2` et `ply` la distance à la racine (coups et null-moves). Le `− ply` fait préférer la victoire la plus rapide et la défaite la plus lointaine, et la valeur d'un même mat ne dépend pas de la profondeur de l'itération (issue #53) ; `i32::MAX/2` plutôt que `i32::MAX` évite les débordements et reste au-dessus de toute valeur heuristique (quelques millions au plus). Tout score au-delà de `±WIN_THRESHOLD = WIN_SCORE − 1000` est un gain / une perte forcés (fenêtres d'aspiration, affichage « win (N plies) » dans l'interface).
3. **Profondeur 0** : **quiescence** (1.8).
4. **Table de transposition** : si la position est connue à une profondeur restante au moins égale et que la borne suffit (exacte ; inférieure ≥ beta ; supérieure ≤ alpha), on renvoie la valeur stockée (un score de mat est d'abord ramené au pli du nœud, voir 1.6).
5. **Null-move pruning** (R = 2, si `depth > 2`, pas deux fois de suite, et pas juste après un 5 cassable, où passer cacherait la capture forcée) : on laisse l'adversaire rejouer et on cherche à `depth − 3` avec une fenêtre nulle. Si même en passant son tour on dépasse `beta` (ou on reste sous `alpha` côté Min), la position est assez forte pour couper. Le hash est modifié par XOR avec une constante le temps de cette recherche pour ne pas polluer la TT.
6. **Coup de la TT d'abord** (génération par étapes) : si la TT a un meilleur coup pour cette position, on le cherche **avant** de générer les autres. S'il provoque une coupure, on ne génère même pas la liste.
7. Sinon **génération** (`get_priority_moves_with_width`, largeur 8, voir 1.7), puis **ordre** :
   1. les 2 **killer moves** de cette profondeur restante (coups qui ont coupé ailleurs au même niveau) ;
   2. les autres coups, triés par **history heuristic** (`history[joueur][x][y] += depth²` à chaque coupure).
8. **PVS (Principal Variation Search)**, dans `search_child` : le premier fils est cherché avec la fenêtre complète ; les suivants avec une fenêtre nulle (`[alpha, alpha+1]` côté Max, `[beta−1, beta]` côté Min), qui sert seulement à prouver qu'ils ne sont pas meilleurs. Si la preuve échoue (`alpha < v < beta`), on refait la recherche avec la fenêtre complète. Avec un bon ordre, la plupart des fils sont réfutés à moindre coût.
9. Mise à jour des killers et de l'history si coupure, puis **stockage TT** (sauf si `aborted`) : valeur, profondeur, type de borne (exacte si `alpha < v < beta` d'origine, sinon inférieure ou supérieure) et meilleur coup.

Pas de coup du tout : seulement sur un **plateau plein** (issue #52), le nœud vaut alors 0 (nulle). Dès qu'il reste une case vide, une case vide à distance ≤ 2 d'une pierre est légale : un double-trois demande, sur deux lignes, une case vide de chaque côté de la pierre posée. Si (18, 18) est occupée, la dernière case vide dans l'ordre de lecture n'a aucune case vide après elle sur ses lignes, donc elle est légale, et elle touche une pierre ; sinon, avec `s` la dernière pierre dans l'ordre de lecture, la case `s + (1, 2)` (ou une case du bord voisine de `s`) est vide, à distance 2 de `s`, et ne peut former un trois libre que sur une ligne. Le générateur ne renvoie donc jamais une liste vide sur un plateau non plein (test `priority_moves_never_empty_on_open_board`), et la racine renvoie toujours un coup légal. Sur plateau plein, `nearby_moves` renvoyait le centre, occupé : la recherche le « jouait » (et le vidait en annulant le coup), et remplir la dernière case pouvait être vu comme une perte ; il ne renvoie plus rien (test `full_board_is_a_draw_in_the_search`).

### 1.5 Pourquoi cet ordre des coups

| Source | Idée |
|---|---|
| Meilleur coup précédent (racine) | Le coup choisi à `d` est souvent encore le meilleur à `d + 1`. |
| Coup TT | Meilleur coup (ou coup de coupure) trouvé pour cette même position, à une profondeur plus faible ou par un autre ordre de coups. |
| Killers | Un coup qui a réfuté un frère réfute souvent les autres (menace locale forte). |
| History | Statistique globale des coups qui coupent, pondérée par `depth²` pour favoriser les coupures proches de la racine. |
| Tri tactique du générateur | Ordre de base : gains, blocages, menaces, puis score tactique (1.7). |

### 1.6 Table de transposition (`src/ai/transposition.rs`, `src/board.rs`)

- **Taille** : 2²⁰ entrées de 24 octets (≈ 24 Mo) par instance d'IA. Indexée par les 20 bits bas du hash. **Allouée au premier `new_search`** : une IA qui ne cherche jamais ne coûte rien.
- **Deux hash Zobrist 64 bits indépendants** : le premier donne l'index et détecte les collisions d'index, le second (`verify`) vérifie qu'il s'agit bien de la même position. Probabilité de fausse correspondance négligeable.
- **Hash incluant les captures** : une clé aléatoire par (couleur, nombre de paires capturées) est XORée dans le hash. Deux positions avec les mêmes pierres mais des compteurs de captures différents ne sont pas la même position (la 5ᵉ paire gagne).
- **Clé par couleur** : les valeurs sont stockées du point de vue de l'IA, et l'évaluation dépend du joueur au trait (elle n'est pas antisymétrique entre les couleurs). Quand l'IA cherche pour Blanc, les deux clés sont XORées avec une constante (`PERSPECTIVE_KEY_WHITE`) : une même instance utilisée pour les deux couleurs (suggestions en hotseat, auto-jeu) ne relit jamais une entrée écrite pour l'autre couleur.
- **Abandon** : un nœud dont le sous-arbre a été coupé par le temps n'est jamais stocké (le drapeau `aborted` est collant). Testé par `tt_not_polluted_by_aborted_iteration`.
- **Âge (génération)** : la table n'est **pas vidée** entre deux coups (les positions du coup précédent sont souvent réutiles). Un compteur de génération sur 6 bits est incrémenté à chaque recherche. Remplacement : même position → on garde l'entrée si elle est plus profonde ; autre position → on remplace sauf si l'entrée existante est de la recherche courante et plus profonde.
- **Scores de mat relatifs au nœud** (issue #53) : un score de mat vaut `WIN_SCORE − ply` depuis la racine, mais une entrée est relue à un autre pli (transposition, autre itération, recherche suivante dont la racine est 2 plis plus loin). On stocke donc la distance **depuis le nœud** (`value_to_tt` : `+ ply` pour un gain, `− ply` pour une perte) et on la reconvertit au pli du nœud qui lit (`value_from_tt`), **avant** de comparer la borne à `alpha` / `beta`. Décaler une borne d'une constante la laisse valide : exacte, inférieure et supérieure se convertissent pareil. Avant, `±(i32::MAX/2 + depth)` était stocké tel quel : relu à une profondeur restante plus petite, un gain paraissait plus rapide qu'il n'était (test `win_scores_from_the_tt_keep_their_distance` : +4 plis après une recherche à 9 relue à 5), et un gain lent tiré de la TT pouvait battre un gain rapide cherché à neuf.
- Contenu d'une entrée : hash, vérification, valeur, profondeur, type de borne + génération (un octet), meilleur coup.

### 1.7 Génération des coups (`src/ai/move_gen.rs`, `src/ai/lines.rs`)

**Une seule passe par nœud.** On construit d'abord des masques de bits par ligne (`LineMasks` : pour chaque couleur, direction et ligne, un `u32` des pierres), en un passage sur le plateau. Les cases candidates sont les cases vides à **distance ≤ 2** d'une pierre (calculées sur les masques d'occupation des lignes). Pour chaque candidate, on lit en un décalage les 11 cases centrées sur elle dans chaque direction (`Around`), puis une **sonde** (`Probe`) calcule, sans toucher au plateau et pour les deux couleurs, ce que donnerait la pose : longueur de la suite formée, meilleure fenêtre de 5 libre par direction (nombre de pierres), paires capturées. La légalité (double-trois) n'est testée que sur les cases qui peuvent être renvoyées.

`get_priority_moves_with_width` renvoie **le premier ensemble non vide** :

| Priorité | Ensemble | Justification |
|---|---|---|
| 0 | L'adversaire vient de faire un 5 cassable : les captures qui le cassent (ou qui font la 5ᵉ paire) | Seuls coups qui ne perdent pas |
| 1 | Coups qui gagnent **tout de suite** : 5ᵉ paire, ou 5 que l'adversaire ne peut ni casser par une capture ni contrer par sa 5ᵉ paire (même test que la recherche : `check_victory_fast` après le coup) | Inutile de chercher plus loin |
| 2 | Blocages d'un coup gagnant adverse (5 ou 5ᵉ paire) : la case elle-même si elle est légale pour moi, **et** les captures qui retirent une pierre dont l'adversaire a besoin pour son 5 ; puis mes 5 non gagnants | Coups forcés ; la capture est parfois la seule défense (case de blocage en double-trois) |
| 3 | Mes quatres ∪ quatres adverses (fenêtre de 5 à 4 pierres, formes trouées comprises, mes 5 non gagnants compris), **tous** | Menaces forcées dans les deux sens ; un trois ouvert adverse donne aussi des cases de quatre adverse, donc les blocages y sont |
| 4 | Mes trois (fenêtre de 5 à 3 pierres), les **5 meilleurs** selon le score tactique | Garder l'initiative |
| 5 | Sinon, les coups calmes : les **10 meilleurs à la racine, 8 en dessous** | Limite du branchement |

**Pourquoi un 5 n'est pas toujours exclusif (issue #50)** : un 5 cassable par capture, ou n'importe quel 5 alors que l'adversaire a 4 paires et une paire à prendre, ne gagne pas : l'adversaire répond par la capture (et gagne s'il atteint 5 paires). Si seuls ces 5 étaient cherchés, la défense (protéger la paire, bloquer) serait invisible. Ils restent donc des candidats parmi les coups forcés. Le test `wins_at_once` fait un `make_move` / `undo_move`, mais seulement sur les rares cases qui font un 5.

**Bloquer par capture (issue #51)** : pour chaque capture possible, on retire des masques de l'adversaire les pierres capturées et on relit la suite qu'il formerait sur chacune de ses cases de 5 (`still_five`) ; si l'une n'est plus un 5, la capture est un blocage. Sans cela, quand la case de blocage est un double-trois pour moi, aucun coup défensif n'était proposé. Et la capture doit être jouée **avant** le 5 : après, l'adversaire peut souvent rejouer la pierre prise et refaire un 5 incassable. Tests : `capture_breaking_a_four_is_a_block`, `ai_breaks_a_four_by_capture_when_the_block_is_forbidden`, `non_winning_five_does_not_hide_the_defence`, `ai_defends_instead_of_playing_a_five_that_loses`.

**Légalité** : un 5 et une capture sont toujours légaux, donc les cases gagnantes (les miennes et celles de l'adversaire) ne sont pas testées pour le double-trois de leur auteur ; un blocage doit être légal pour moi. Pour les quatres adverses (priorité 3), la case doit être légale pour l'adversaire (sinon ce n'est pas une menace) et pour moi.

**Score tactique** (tri) : `quick_move_score / 10`, + 1 000 000 si le coup gagne, + 10 000 par paire capturée, + 50 000 par direction où la meilleure fenêtre atteint 4 pierres, + 2 000 par direction où elle atteint 3.

**`quick_move_score`** : `attaque + 0,9 × défense + captures + 0,9 × captures empêchées + (20 − distance de Manhattan au centre) × 10`. Attaque/défense : pour chaque direction, la suite consécutive que formerait la pierre (pour moi, puis pour l'adversaire à la même case) et ses extrémités libres, notée avec `SCORE_*` : 5+ = 1 000 000, 4 ouvert = 50 000, 4 fermé = 8 000, 3 ouvert = 5 000, 3 fermé = 200, 2 ouvert = 100, 2 fermé = 10. Captures (`capture_move_value`) : 1 000 000 si le coup atteint 5 paires, sinon `paires × 4 000 × (1 + paires déjà prises)`. Ces valeurs ne servent qu'au **tri** ; elles sont indépendantes de l'échelle de l'évaluation.

**Garantie de non-régression** : l'ancien générateur est gardé dans `move_gen_reference.rs` (compilé seulement en test), écrit simplement avec `make_move` / `undo_move` ; chaque changement de comportement (#48, #50, #51) y est reporté avec la même sémantique. Des tests sur des positions aléatoires vérifient que le nouveau renvoie **exactement les mêmes coups dans le même ordre**, et que la légalité calculée sur les masques égale `is_valid_move_reference`.

#### Le compromis de largeur (10 à la racine, 8 en dessous)

- La profondeur **≥ 10** est une exigence dure du sujet, avec **< 500 ms** en moyenne. En ouverture et en milieu de partie calmes, il n'y a pas de coup forcé, donc chaque nœud a la largeur maximale : c'est là que la profondeur est la plus difficile à atteindre.
- Le nombre de nœuds croît comme `b^(d/2)` au mieux. Passer de 10 à 8 sur les ~9 plis internes divise l'arbre par environ `(10/8)^(9/2) ≈ 2,7`, soit à peu près une profondeur de plus dans le même temps.
- La racine garde 10 coups : c'est le choix réel de l'IA, et elle ne coûte qu'un facteur linéaire.
- **Ce qui n'est pas coupé** : les ensembles forcés (gain, blocage, casser un 5, quatres des deux camps) sont renvoyés en entier. La largeur ne touche que les coups calmes, triés par score tactique : le risque est de rater un coup calme classé 9ᵉ ou 10ᵉ à un nœud interne, jamais une menace.
- Le choix est **délibéré** : une largeur plus grande jouerait peut-être un peu mieux positionnellement, mais ne tiendrait pas la profondeur 10 dans le budget, ce qui fait échouer le projet.
- Dans le code : `MAX_CANDIDATES = 10`, `DEEP_CANDIDATES = 8`, `FULL_WIDTH_PLIES = 0` (seule la racine est en pleine largeur).

### 1.8 Quiescence (`quiescence_search`)

À profondeur 0, évaluer une position en plein échange tactique donne un score trompeur (**effet d'horizon** : une capture ou un quatre juste après la feuille change tout). On part de l'évaluation statique (*stand pat* : le joueur peut « ne rien faire de tactique »), puis on n'explore que les **coups tactiques** (`get_tactical_moves`) : captures et coups qui forment une fenêtre de 4, triés (gain, puis captures, puis longueur), **5 au plus**, sur **3 plis** au plus. Coupure immédiate si le stand pat suffit déjà.

---

## 2. Heuristique

Code : `src/ai/heuristic/`. `evaluate_position(board, player)` renvoie un score du point de vue de `player`. En interne tout est calculé du point de vue du **joueur au trait** (`board.turn`), puis négatif si `player` est l'autre joueur.

### 2.1 Deux étages

1. **Par ligne** (`patterns.rs`) : chaque ligne du plateau (19 lignes, 19 colonnes, 37 + 37 diagonales) est lue en deux masques de bits (pierres noires, pierres blanches) et donne, pour chaque joueur, un **score positionnel** et **au plus une classe de menace**.
2. **Combinaison** (`eval.rs`, `evaluate_for_mover`) : les sommes par joueur (en cache) sont combinées selon **qui a le trait**, avec les captures.

### 2.2 Score positionnel (`WINDOW_WEIGHT`)

Pour chaque fenêtre de 5 cases de la ligne **sans pierre adverse**, on ajoute `WINDOW_WEIGHT[n]`, `n` = nombre de mes pierres dans la fenêtre :

| n | 0 | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| poids | 0 | 4 | 40 | 400 | 1 500 | 1 500 |

- Croissance exponentielle (×10 par pierre jusqu'à 3) : une forme longue vaut beaucoup plus que des pierres éparses.
- Une fenêtre avec une pierre adverse vaut 0 : on ne pourra jamais y faire 5.
- Une pierre appartient à plusieurs fenêtres : une forme qui a de la **place** des deux côtés (ouverte) est comptée dans plus de fenêtres qu'une forme collée à un bord ou à une pierre adverse. C'est ainsi que l'« ouverture » est récompensée sans règle spéciale.
- 4 et 5 sont plafonnés à 1 500 : leur vraie valeur passe par la classe de menace (ci-dessous), ce terme n'est qu'un gradient pour guider le jeu calme.

### 2.3 Classes de menace (une par ligne et par joueur)

Calculées sur la **ligne entière**, pas sur des fenêtres isolées, pour distinguer `_XXXX_` de `OXXXX_` et compter un quatre **une seule fois** (et non une fois par fenêtre qui le contient) :

| Classe | Définition |
|---|---|
| `FIVE` | 5 pierres consécutives ou plus |
| `FOUR_OPEN` | au moins **2 cases distinctes** complètent un 5 (imparable : un seul coup ne bloque pas les deux) ; inclut `X_XXX_X` |
| `FOUR` | exactement **1** case complète un 5 ; inclut les quatres troués `XX_XX`, `XXX_X` |
| `THREE_OPEN` | un coup fait un quatre droit ouvert `_XXXX_` : il existe une fenêtre de 6 `_ ???? _` dont les 4 cases du milieu ont 3 de mes pierres et 1 vide ; inclut `_X_XX_`. Un trois collé au bord n'est **pas** ouvert |

Les cases qui complètent un 5 sont les cases vides des fenêtres libres à 4 pierres. Une ligne n'a qu'une classe : la plus forte.

### 2.4 Combinaison selon le joueur au trait (`evaluate_for_mover`)

Notations : `s` = joueur au trait, `o` = l'autre ; `ps`, `po` = paires déjà capturées ; `cap[s]`, `cap[o]` = pierres capturables de chacun.

Tests décisifs, dans l'ordre :

1. `po ≥ 5` → **−1 000 000** ; `ps ≥ 5` → **+1 000 000** (`SCORE_FIVE`).
2. Le joueur au trait a un 5 sur le plateau : l'adversaire vient de jouer sans le casser. Incassable → **+1 000 000**, cassable → **+500 000**. Ce test passe avant celui du 5 adverse, qui est forcément le plus récent : le plus ancien gagne, comme dans `check_victory_fast`, qui regarde `prev_move` en premier.
3. Le joueur au trait a 4 paires et une paire adverse est capturable → **+500 000** (`WIN_NEXT_MOVE`) : la 5ᵉ paire gagne tout de suite, **même contre un 5 incassable** (règle de l'issue #37, issue #49).
4. L'adversaire a un 5 : incassable (5 pierres consécutives dont aucune n'est capturable, `has_unbreakable_five`) → **−1 000 000** ; cassable → **−400 000** (`UNSTOPPABLE`). Le joueur au trait **doit** le casser tout de suite : ses propres quatres ne comptent pas (compléter son 5 perd contre le 5 adverse, plus ancien), et casser le 5 laisse un quatre troué que l'adversaire rebouche : c'est en pratique un quatre ouvert (issue #49).
5. Le joueur au trait a un quatre (ouvert ou non) → **+500 000** (`WIN_NEXT_MOVE`) : il gagne au coup suivant.
6. L'adversaire a un quatre ouvert, ou deux quatres → **−400 000** (`UNSTOPPABLE`) : un seul coup ne pare pas deux cases.

Sinon, somme des termes statiques :

| Terme | Valeur | Raison |
|---|---|---|
| Positionnel | `score[s] − score[o]` | 2.2 |
| Mon trois ouvert, et l'adversaire n'a aucun coup forçant | **+60 000** (`TEMPO_THREAT`) | Je le transforme en quatre ouvert avant qu'il puisse réagir : gain au tempo |
| Sinon, l'adversaire a un coup forçant **et** un trois ouvert (quatre-trois) | **−60 000** | Parer son quatre laisse son trois vivant |
| Sinon, l'adversaire a ≥ 2 trois ouverts et moi aucun | **−30 000** | Je ne peux en bloquer qu'un |
| Trois ouverts | `(mes trois − ses trois) × 4 000` (`THREE_OPEN_VALUE`) | Menace à parer ou à exploiter |
| Coups forçants adverses | `− nb × 8 000` (`FOUR_WAITING`) | Un quatre adverse (ou sa 5ᵉ capture possible) m'oblige à répondre : je perds un tempo |
| Paires capturées | `PAIR_VALUE[ps] − PAIR_VALUE[po]`, `PAIR_VALUE = [0, 1 000, 2 500, 6 000, 15 000]` | Convexe : chaque paire rapproche de la victoire par capture ; à 4 paires la prochaine capture gagne |
| Paires adverses capturables | `+ ⌊cap[o]/2⌋ × 900 × (1 + ps)` (`CAPTURE_CHANCE`) | Je peux les prendre **maintenant** ; vaut plus quand j'ai déjà des paires |
| Mes paires capturables | `− ⌊cap[s]/2⌋ × 300 × (1 + po)` (`CAPTURE_RISK`) | L'adversaire doit d'abord attendre son tour : risque moindre (300 < 900) |

« Coup forçant adverse » = son quatre (au plus un ici, sinon cas 4) + 1 s'il a 4 paires et une de mes paires est capturable.

**Pourquoi le joueur au trait change tout** : un quatre vaut une victoire pour celui qui a le trait, mais seulement une menace à parer pour l'autre. Un trois ouvert pour le joueur au trait devient un quatre ouvert ; pour l'autre, il sera bloqué. Sans ce terme, l'évaluation oscille entre profondeurs paires et impaires et sous-estime les attaques. Les tests `heuristic_tempo`, `open_three_is_worth_more_to_the_side_to_move`, `four_to_move_wins_four_waiting_is_only_a_threat` le vérifient.

**Pourquoi cette échelle** : `1 000 000 > 500 000 > 400 000 > 60 000 > termes statiques`. Un vrai 5 est toujours au-dessus de n'importe quelle combinaison de menaces ; un gain au prochain coup est au-dessus d'une menace imparable adverse (on joue avant) ; les valeurs de mat de la recherche (`i32::MAX/2`) sont encore au-dessus. Les termes statiques restent en pratique bien sous 60 000, donc une menace tactique décisive n'est jamais noyée par le positionnel.

### 2.5 Évaluation incrémentale (`cache.rs`)

Réévaluer les 112 lignes à chaque feuille coûterait trop cher. Le plateau garde des caches : `score_cache[joueur]`, `threat_cache[joueur][classe]`, `capturable_cache[joueur]`. Une ligne ne dépend que de ses propres cases, donc `make_move_with_caches` :

1. repère les lignes qui passent par une case modifiée : les 4 lignes de la pierre posée, plus celles de chaque pierre capturée (sans doublon) ;
2. évalue ces lignes avant le coup, joue le coup, les réévalue, puis `cache += nouveau − ancien` ;
3. met à jour les pierres capturables localement : pour un coup sans capture, l'« étoile » des cases à distance ≤ 2 sur les 4 lignes (seules pierres dont l'état peut changer) ; pour un coup avec capture, un carré de rayon 5.

Le cas sans capture (le plus fréquent) ne fait aucune allocation. `undo_move` restaure les caches depuis `MoveUndo` en O(1). Le test `audit_cache_exact_random_games_with_captures` compare les caches à un recalcul complet à chaque coup de parties aléatoires riches en captures.

### 2.6 Compromis à assumer

- Une seule classe de menace par ligne : deux menaces sur la même ligne comptent pour une (rare, et la recherche la voit).
- Les pierres capturables sont comptées puis divisées par 2 : approximation du nombre de paires.
- `has_unbreakable_five` est un parcours complet, mais n'est appelé que quand le cache signale un 5 (très rare, la recherche s'arrête dessus).
- Les scores de tri (`SCORE_*` de `quick_move_score`) sont une échelle séparée, uniquement pour l'ordre des coups.

---

## 3. Détection du double-trois

Code : `src/rules.rs` (`is_valid_move`, `creates_double_three`), `src/ai/lines.rs` (`free_three_through`, même algorithme sur les masques pour la génération de coups), motifs dans `src/board.rs`.

### 3.1 Définition

Un **free-three** est un alignement de 3 qui peut devenir un **quatre ouvert** (`_XXXX_`) s'il n'est pas bloqué. Sur une fenêtre de 6 cases, 4 formes :

```
FREE_THREES = [
  _ _ X X X _     [0,0,1,1,1,0]
  _ X X X _ _     [0,1,1,1,0,0]
  _ X _ X X _     [0,1,0,1,1,0]
  _ X X _ X _     [0,1,1,0,1,0]
]
```

La case vide supplémentaire des deux premières formes impose de la place pour faire `_XXXX_` : `O_XXX_O` ou un trois collé au bord n'est **pas** un free-three.

### 3.2 Algorithme (`is_valid_move` → `creates_double_three`)

1. Case hors plateau ou occupée : illégal.
2. **Exception de capture** : si la pose capture au moins une paire (`capture_mask ≠ 0`), le coup est **légal**, même s'il crée un double-trois.
3. Pour chacune des 4 directions, on construit une **ligne virtuelle de 11 cases** (décalages −5 à +5 autour de la case jouée) : la case jouée compte comme ma pierre (pose virtuelle, pas de clone du plateau), mes pierres = 1, vides = 0, pierre adverse ou hors plateau = bloqué (ne correspond à aucun motif).
4. On teste les **6 fenêtres de 6 cases qui contiennent la case jouée** (débuts de −5 à 0) contre les 4 motifs. Comme la case jouée vaut « ma pierre » et que les cases 0 des motifs exigent du vide, un motif trouvé passe forcément **par la pierre jouée** : un free-three déjà présent ailleurs sur la ligne n'est pas compté (test `preexisting_free_three_elsewhere_does_not_count`).
5. Une direction compte au plus 1. Si **deux directions ou plus** ont un free-three, le coup est **interdit**, sauf s'il aligne 5 pierres ou plus (`completes_five` : suite comptée de part et d'autre de la pose virtuelle, dans les 4 directions ; voir 3.3). Ce test n'est fait que sur les rares cases à double-trois.

Coût : 4 × 11 lectures + 4 × 6 × 4 comparaisons, sans allocation. La version sur masques (`free_three_through`) fait la même chose par décalages de bits ; les deux sont comparées à l'ancienne implémentation par clonage (`is_valid_move_reference`) sur des positions aléatoires.

### 3.3 Ce qui est légal

- Le **double-quatre** et le **quatre-trois** sont légaux : le sujet n'interdit que le double-trois (tests `double_four_is_legal_in_every_direction_pair`, `audit_four_three_is_legal`).
- Un double-trois créé **par une capture** est légal.
- Un double-trois créé **par un coup qui aligne 5 ou plus** est légal (issue #38) : la victoire prime. Le sujet ne dit rien de ce cas ; c'est l'interprétation la plus répandue, et la plus cohérente avec le but de la règle : le double-trois est interdit parce qu'il crée deux menaces qu'on ne peut pas parer toutes les deux, alors qu'un 5 termine déjà la partie. L'interdire obligerait à refuser un coup gagnant, et l'adversaire n'aurait pas à bloquer un quatre dont la seule case gagnante serait « interdite », ce qui est contre-intuitif. Le 5 reste soumis à la règle de capture en fin de partie (4.3). Dans la génération de coups, `is_valid` (`move_gen.rs`) fait la même exception avec la longueur de suite de la sonde (`Probe::line ≥ 5`) : le coup est proposé comme coup gagnant, et comme blocage pour l'adversaire. Tests : `five_with_double_three_is_legal_issue_38`, `five_with_double_three_is_legal_in_every_direction`, `five_with_double_three_matches_reference`, `ai_plays_five_that_is_also_a_double_three`.
- **Il reste toujours un coup légal tant qu'une case est vide** (issue #41). Les quatre motifs de free-three ont une case vide à chaque bout, de part et d'autre de la pierre posée : un double-trois demande donc une case vide de chaque côté de la pose, sur deux lignes. La dernière case vide dans l'ordre de lecture (ligne par ligne) n'a aucune case vide après elle sur ses quatre lignes : elle ne peut pas être un double-trois, donc elle est légale pour les deux couleurs. « Aucun coup légal » veut donc dire « plateau plein ». `Game::has_legal_move` teste les cases vides en partant de la dernière : la première sonde répond (sauf si la règle Pro refuse la case, on continue alors), le test après chaque coup coûte donc un seul `is_valid_move`. Il n'est fait que dans l'interface, jamais dans la recherche. Tests : `last_empty_cell_is_always_legal` (positions aléatoires denses), `full_board_ends_in_a_draw`, `full_board_is_a_draw_in_every_mode`, `drawn_game_round_trip`.

---

## 4. Captures et règle de fin de partie

### 4.1 Captures (`Board::capture_mask`, `make_move`)

Pour chacune des 8 directions à partir de la pierre posée `P` : si les cases +1 et +2 sont adverses et la case +3 est à `P`, on retire les deux pierres adverses. `capture_mask` renvoie un bit par direction. On met à jour le hash Zobrist (XOR des pierres retirées, et changement de la clé du compteur de captures) et le compteur de paires, et on garde les pierres retirées dans `MoveUndo`.

- Exactement 2 pierres : `P O O O P` ne capture rien.
- **Jouer dans une tenaille est sans danger** : seules les captures faites par le joueur qui pose sont cherchées.

### 4.2 Victoire par capture

5 paires (10 pierres) : `check_victory` et `check_victory_fast` le testent avant les alignements.

### 4.3 Règle de fin de partie

**Dans la GUI (`check_victory`, après chaque coup) :**

1. On cherche un alignement de 5 pour le joueur au trait (un 5 qu'il n'a pas cassé à son tour : il gagne), puis pour celui qui vient de jouer.
2. Pour ce dernier, on teste chaque pierre de l'alignement : si elle est capturable (`is_capturable`) et que, sans elle, il n'y a plus d'alignement gagnant, la ligne peut être **cassée** → **pas de victoire**, la partie continue.
   De même si l'adversaire a déjà 4 paires et qu'une paire du joueur aligné est capturable **n'importe où** sur le plateau (`has_capturable_pair`) : sa 5ᵉ paire le ferait gagner par capture, même si l'alignement est incassable (issue #37).
3. L'adversaire doit **jouer** la capture. Si c'est sa 5ᵉ paire (il en avait 4), il gagne par capture au test suivant. S'il joue autre chose, le 5 est encore là et gagne au test suivant (étape 1).
4. On n'accorde jamais la victoire à l'adversaire à 4 paires **avant** qu'il ait joué la capture (test `endgame_opponent_at_four_pairs_wins_by_breaking_capture`).

**Dans la recherche (`check_victory_fast`)**, en ne regardant que les lignes du dernier et de l'avant-dernier coup :

1. Captures ≥ 5 → victoire.
2. Si l'avant-dernier coup (`prev_move`) avait fait un 5 et qu'il est toujours sur le plateau (`has_five_around`, qui gère aussi le cas où la pierre de `prev_move` a été capturée), son auteur gagne : l'adversaire a eu sa chance et ne l'a pas cassé.
3. Si le dernier coup fait un 5 qui contient 5 pierres consécutives **non capturables**, il gagne tout de suite, sauf si l'adversaire a 4 paires et une paire à capturer ailleurs (`has_capturable_pair`, scan complet, mais seulement dans ce cas rare : le chemin courant ne change pas). Sinon (5 cassable, test conservateur, ou 5ᵉ paire possible) la recherche continue, et au nœud suivant le générateur ne propose **que** les captures qui cassent le 5 ou font la 5ᵉ paire (`find_five_breaking_moves`). Le null-move et le coup TT sont désactivés dans ce cas.

L'heuristique reste cohérente : un 5 cassable adverse vaut une menace (quatre ouvert), pas une victoire, mais une menace à parer **avant** de jouer ses propres quatres ; et à 4 paires, une paire adverse capturable l'emporte sur un 5 incassable (2.4).

---

## 5. Performance

Objectif du sujet : moins de 500 ms en moyenne par coup et profondeur ≥ 10.

### 5.1 Mesure

```bash
cargo test --release bench_100_moves_min_depth_10 -- --ignored --nocapture
```

Auto-jeu de 100 coups avec les réglages de la GUI (profondeur max 15, 450 ms), nouvelle partie quand une partie se termine. Le test échoue si la moyenne dépasse 500 ms ou si une profondeur terminée est < 10.

Mesure du 23/09/2026 sur `main` (`2de71b1`), AMD EPYC 9354P, 2 vCPU, build release :

| Mesure | `bench_100_moves_min_depth_10` (100 coups, 3 parties) | `audit_selfplay_depth` (30 coups) |
|---|---|---|
| Profondeur terminée minimale | **10** | **10** |
| Profondeur moyenne | 14,4 | 14,3 |
| Temps moyen par coup | **183 ms** | 303 ms |
| Temps maximal | 451 ms | 451 ms |
| Vitesse | ≈ 353 000 nœuds/s | ≈ 364 000 nœuds/s |

Lecture : en ouverture (premiers coups de chaque partie), la recherche utilise tout le budget de 450 ms et termine les profondeurs 10 à 12. Ensuite les coups forcés réduisent le branchement et la recherche atteint le plafond `max_depth = 15` bien avant la fin du budget, d'où la moyenne basse. Commande d'audit : `cargo test --release audit_selfplay_depth -- --ignored --nocapture` (30 coups d'une seule partie).

À refaire sur la machine de soutenance : les nœuds/s et donc la profondeur dépendent du CPU. En partie : `cargo run --release --features debug` affiche une ligne par coup sur stderr.

### 5.2 Techniques utilisées

| Technique | Où | Effet |
|---|---|---|
| Budget de 450 ms, marge de 50 ms avant une nouvelle profondeur, abandon de la profondeur interrompue | `minimax.rs` | Temps par coup borné par construction |
| Approfondissement itératif + aspiration | `minimax.rs` | Coup disponible à tout moment, fenêtres étroites, meilleur ordre |
| Alpha-bêta + PVS | `minimax.rs` | Élagage ; PVS profite du bon ordre |
| TT Zobrist (1 M entrées, double hash, captures dans la clé, clé par couleur, génération) | `transposition.rs`, `board.rs` | Réutilise les transpositions et fournit le coup TT |
| Coup TT avant génération | `minimax.rs` | Une coupure sur le coup TT évite toute la génération |
| Killers + history | `minimax.rs` | Ordre des coups sans connaissance du jeu |
| Null-move pruning (R = 2) | `minimax.rs` | Coupe tôt les positions nettement gagnantes |
| Génération en une passe sur masques de bits | `move_gen.rs`, `lines.rs` | Chaque case candidate sondée une fois pour les deux couleurs, sans `make_move` ; chemin critique de la recherche ≈ 5× plus rapide (#10), à coups identiques |
| Candidats à distance ≤ 2, coups forcés prioritaires, largeur 10 / 8 | `move_gen.rs` | Branchement de 1 à 10 au lieu de ~300 |
| Évaluation par lignes en masques de bits, caches incrémentaux | `heuristic/` | Feuille en O(1), mise à jour en 4 lignes par coup calme |
| Make/undo sur un seul plateau, hash Zobrist incrémental | `board.rs` | Pas de clone par nœud |
| `check_victory_fast` | `rules.rs` | Test de victoire limité aux lignes des deux derniers coups |
| Profil release : `opt-level=3`, LTO, `codegen-units=1` | `Cargo.toml` | Optimisation à l'édition de liens |

Absent : **pas de parallélisme** (pas de `rayon`). La recherche tourne dans un seul thread, séparé de celui de l'interface.

### 5.3 Mémoire et stabilité

- Une TT = 24 Mo, allouée seulement si l'instance cherche. La GUI a au plus 4 instances (jeu, IA noire, IA blanche, suggestion), soit 96 Mo au pire ; en pratique 1 ou 2 selon le mode. Les instances sont réutilisées d'un coup à l'autre (le worker rend toujours l'IA, même pour un résultat obsolète) : pas de réallocation.
- Récursion bornée : profondeur ≤ 30 (curseur) + 3 plis de quiescence. Les tampons par nœud (sondes des cases candidates) sont de quelques Ko sur la pile.
- Tables Zobrist initialisées une seule fois (`OnceLock`), sans risque entre threads.
- Le chargement JSON ne panique jamais (erreurs renvoyées à l'interface, taille limitée à 1 Mo).

---

## 6. Interface et thread de l'IA

- `gui/ai_worker.rs` : chaque recherche **prend possession** d'une `MinimaxAI` et la déplace dans un thread ; le thread renvoie l'IA et le résultat (coup, temps, profondeur, nœuds, score) par un canal `mpsc`. L'interface n'est jamais bloquée.
- **Numéro de génération** : chaque recherche est étiquetée avec la génération courante ; nouvelle partie, undo/redo, chargement ou changement de mode incrémentent la génération. Un résultat d'une ancienne génération est ignoré, mais l'IA est récupérée.
- **Timer toujours affiché** : pendant une recherche, le panneau affiche le temps écoulé en direct (rafraîchi toutes les ~16 ms) ; sinon la durée du dernier calcul. Couleur verte < 300 ms, orange ≤ 500 ms, rouge au-delà.
- Suggestions en hotseat : une IA dédiée (profondeur 8, 200 ms), qui ne bloque pas une recherche de l'IA de jeu.
- **Positions de démonstration** (section *Demo positions*, `gui/demos.rs`, fichiers `positions/*.json` embarqués avec `include_str!`) : un clic charge une position et son mode, la consigne (coup à jouer) reste affichée en haut du panneau. Ordre conseillé pendant la soutenance, avec la partie du document qui l'explique :
  1. *Captures: single and multiple* et *X O _ X: no self-capture* → 4.1 ;
  2. *Win by 10 captures* → 4.2 ;
  3. *Endgame capture: breakable five* puis *opponent at 4 pairs* → 4.3 ;
  4. *Double-three (forbidden)* puis *blocked (legal)* (exemple a/b de l'annexe du sujet, avec et sans la pierre qui bloque), *by capture (legal)*, *Three blocked by the edge / by a stone* → 3 ;
  5. *AI blocks a four / an open three* (Humain vs IA) → 1.7 (coups forcés jamais coupés).

  Ce sont des sauvegardes normales : les pierres isolées sur les bords ne servent qu'à donner le trait au bon joueur. Les tests de `gui/demos.rs` vérifient que chaque position se charge et que le coup indiqué a bien l'effet annoncé (capture, refus, victoire, blocage par l'IA) ; ils montrent aussi, pour chaque trois bloqué, que la même forme non bloquée est refusée.
- Bonus : undo/redo par rejeu de l'historique (`gui/game.rs`), difficulté (profondeur 1–30, temps 100–500 ms, au-delà seulement en cochant *Allow > 500 ms*), sauvegarde JSON (`gui/save.rs`), ouvertures Standard/Pro/Swap/Swap2 (`gui/opening.rs`), spectateur IA vs IA (pause, pas à pas, délai). Raccourcis : Ctrl+Z, Ctrl+Y / Ctrl+Shift+Z.

---

## 7. Questions probables

- **Pourquoi alpha-bêta donne-t-il le même résultat que minimax ?** On ne coupe qu'une branche dont on a prouvé qu'elle ne peut pas modifier la valeur du parent : l'adversaire a déjà une meilleure option ailleurs.
- **Qu'apporte PVS ?** Si le premier coup est le bon (ce que l'ordre vise), prouver que les autres sont moins bons avec une fenêtre nulle coûte moins cher qu'une recherche complète. On ne paie une re-recherche que si la preuve échoue.
- **À quoi sert l'approfondissement itératif s'il refait le travail ?** Un coup est disponible dès que le temps expire, et l'ordre des coups (TT, killers, history, meilleur coup précédent) rend la profondeur suivante beaucoup moins chère. Les petites profondeurs sont négligeables devant la dernière.
- **Pourquoi 8 candidats sous la racine au lieu de 10 ?** Pour tenir la profondeur 10 exigée dans le budget (≈ 2,7× moins de nœuds). Les coups forcés ne sont jamais coupés ; seuls les coups calmes mal classés peuvent être ratés. Voir 1.7.
- **Pourquoi 450 ms et pas 500 ?** La limite porte sur la moyenne ; 450 ms plus la marge de 50 ms laissent de la place pour la génération des coups racine et le thread de l'interface, et garantissent une moyenne sous 500 ms même sur une machine plus lente.
- **Pourquoi deux hash Zobrist ?** L'index n'utilise que 20 bits ; le premier hash complet détecte les collisions d'index et le second, indépendant, rend une fausse correspondance quasi impossible.
- **Pourquoi mettre les captures et la couleur dans la clé TT ?** Mêmes pierres mais compteurs de captures différents = positions différentes (la 5ᵉ paire gagne). Et l'évaluation dépend du joueur au trait : une entrée écrite en cherchant pour Noir n'est pas valable pour Blanc.
- **Comment l'IA préfère-t-elle le gain le plus rapide ?** Un mat vaut `WIN_SCORE − ply` (distance à la racine). Dans la TT il est stocké en distance au nœud et reconverti à la lecture, comme en échecs : la même entrée garde le même sens quel que soit le pli, l'itération ou le coup où on la relit (1.6).
- **Que se passe-t-il si le temps expire au milieu d'une profondeur ?** Le drapeau `aborted` remonte toute la pile, rien n'est stocké dans la TT, le résultat partiel est jeté et on joue le coup de la profondeur précédente.
- **Comment l'IA voit-elle les captures ?** Dans l'arbre (captures jouées par `make_move`, hash mis à jour), dans le générateur (captures prioritaires, cassage de 5, 5ᵉ paire gagnante), dans l'heuristique (paires prises, paires capturables des deux côtés, 5 cassable = simple menace) et dans la quiescence.
- **Pourquoi un 5 cassable n'est-il pas une victoire dans la recherche ?** Règle du sujet : l'adversaire peut le casser par une capture. La recherche continue d'un pli et ne génère que les captures qui cassent ; si aucune n'est jouée, le 5 gagne au pli suivant.
- **Pourquoi le double-quatre est-il autorisé ?** Le sujet n'interdit que le double-trois.
- **Et si un joueur n'a plus que des coups interdits ?** Impossible tant qu'une case est vide : la dernière case vide est toujours légale (3.3). La nulle est détectée par `Game` après chaque coup, quel que soit le mode.
- **Un coup qui fait 5 et un double-trois est-il légal ?** Oui : la victoire prime (3.3). La règle vise les menaces imparables, pas un coup qui gagne déjà ; c'est aussi l'interprétation la plus courante.
