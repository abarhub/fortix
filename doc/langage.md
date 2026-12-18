# Langage de script pocshell

## Types

| Type | Exemple | Description |
|------|---------|-------------|
| Entier | `42`, `-7` | Entier signé 64 bits (i64) |
| Décimal | `3.14`, `-0.5` | Flottant 64 bits (f64) |
| Chaîne | `"hello"`, `'raw'` | Guillemets doubles (interpolation) ou simples (littéral) |
| Booléen | `true`, `false` | |
| Tableau | `[1, 2, 3]` | Séquence de valeurs, aussi produit par les ranges et `split` |
| Map | `{name: "Alice", age: 30}` | Associations clé-valeur ordonnées |
| Null | `null` | Absence de valeur |

La promotion de type est automatique : un calcul mixte entier/décimal produit un décimal.

### Chaînes multilignes

Les triple-quotes permettent d'écrire des chaînes sur plusieurs lignes :

```sh
texte = """
ligne 1
ligne 2
ligne 3
"""
```

`"""..."""` supporte l'interpolation (`$var`), `'''...'''` est littéral (pas d'interpolation). Le premier saut de ligne après l'ouverture est ignoré.

```sh
name = "Alice"
msg = """
bonjour $name
bienvenue
"""

raw = '''
pas d'interpolation $ici
'''
```

## Variables

```sh
name = "Alice"
x = 42
result = $x + 10
mixed = $a * 2 + $b
```

Après `=` ou `+=`, les expressions arithmétiques et logiques sont écrites directement, sans parenthèses.
Les parenthèses restent nécessaires pour les appels de fonction : `r = (len $arr)`.

Accès avec `$` : `$name`, `$x`. L'interpolation fonctionne dans les chaînes à guillemets doubles : `"bonjour $name"`.

### Opérateurs composés

```sh
x = 10
x += 5    # x = 15
x -= 3    # x = 12
x *= 2    # x = 24
x /= 4    # x = 6
x %= 4    # x = 2
```

Fonctionne aussi en boucle : `for i in (1..5) { sum += $i }`

### Destructuring

L'assignation par destructuring permet d'extraire plusieurs valeurs d'un coup :

```sh
# Depuis un tableau
[a, b, c] = [10, 20, 30]
echo $b                    # 20

# Depuis une map
{name, age} = {name: "Alice", age: 30}
echo "$name a $age ans"    # Alice a 30 ans
```

Si le tableau a plus d'éléments que de variables, les éléments en trop sont ignorés. Les clés absentes d'une map donnent une chaîne vide.

## Tableaux

```sh
a = [1, 2, 3]
vide = []
mixed = ["hello", 42, true]
nested = [[1, 2], [3, 4]]
```

Accès par index (base 0) :

```sh
($a[0])          # 1
($a[2])          # 3
($nested[1][0])  # 3
```

Les tableaux sont des flux : toutes les opérations de stream (`each`, `where`, `map`, `count`) fonctionnent dessus.

```sh
[10, 20, 30] | each { echo $it }
[1, 2, 3, 4] | where ($it > 2) | count   # 2
```

## Maps (dictionnaires)

```sh
m = {name: "Alice", age: 30}
vide = {}
```

Les clés sont des identifiants ou des chaînes. Les valeurs peuvent être de n'importe quel type.

Accès par clé :

```sh
($m["name"])     # "Alice"
($m["age"])      # 30
```

## Opérateurs arithmétiques

| Opérateur | Description |
|-----------|-------------|
| `+` | Addition (ou concaténation de chaînes) |
| `-` | Soustraction |
| `*` | Multiplication |
| `/` | Division |
| `%` | Modulo |
| `-expr` | Négation unaire |

Les expressions doivent être entre parenthèses : `($x + 5)`, `($a * $b)`.

## Opérateurs de comparaison

| Opérateur | Description |
|-----------|-------------|
| `==` | Égalité |
| `!=` | Inégalité |
| `>` | Supérieur |
| `<` | Inférieur |
| `>=` | Supérieur ou égal |
| `<=` | Inférieur ou égal |

Les comparaisons s'utilisent dans les parenthèses : `($x > 5)`, `($a == $b)`.
En dehors des parenthèses, `>` et `>>` sont des redirections.

## Opérateurs logiques

| Opérateur | Description |
|-----------|-------------|
| `and` | ET logique (court-circuit) |
| `or` | OU logique (court-circuit) |
| `not` | Négation logique |

```sh
if ($x > 0 and $x < 100) { echo "dans l'intervalle" }
```

## Structures de contrôle

### if / else

```sh
if $x > 0 {
    echo "positif"
} else {
    echo "négatif ou nul"
}
```

Chaînage possible avec `else if` :

```sh
if $x > 0 {
    echo "positif"
} else if $x == 0 {
    echo "nul"
} else {
    echo "négatif"
}
```

Les parenthèses autour de la condition sont optionnelles. On peut utiliser des appels de fonction dans la condition : `if (len $arr) > 0 { ... }`.

### for

Itération sur un range, un tableau, une chaîne ou les clés d'une map :

```sh
for i in (1..10) {
    echo $i
}

for x in [10, 20, 30] {
    echo $x
}

arr = [1, 2, 3]
for x in $arr {
    echo $x
}

for c in "hello" {
    echo $c           # h, e, l, l, o
}

for k in {a: 1, b: 2} {
    echo $k           # a, b (clés)
}
```

#### For avec index

La syntaxe `for i, v in ...` donne accès à l'index (base 0) et à la valeur :

```sh
for i, v in ["a", "b", "c"] {
    echo "$i: $v"       # 0: a, 1: b, 2: c
}

for idx, ch in "hello" {
    echo "$idx=$ch"     # 0=h, 1=e, ...
}
```

### while

```sh
x = 10
while $x > 0 {
    echo $x
    x = $x - 1
}
```

### break / continue

`break` sort de la boucle courante, `continue` passe à l'itération suivante. Fonctionnent dans `for`, `while` et `each`.

```sh
for i in (1..10) {
    if $i == 5 { break }
    echo $i                # 1, 2, 3, 4
}

sum = 0
for i in (1..5) {
    if $i == 3 { continue }
    sum += $i              # 1 + 2 + 4 + 5 = 12
}
```

### match

Pattern matching sur une valeur. Chaque branche utilise `=>` suivi d'un bloc. `_` est le wildcard (cas par défaut).

```sh
x = 2
match $x {
    1 => { echo "un" }
    2 => { echo "deux" }
    3 => { echo "trois" }
    _ => { echo "autre" }
}
```

Fonctionne avec tous les types (entiers, chaînes, booléens, etc.) :

```sh
lang = "fr"
match $lang {
    "fr" => { echo "Bonjour" }
    "en" => { echo "Hello" }
    _ => { echo "?" }
}
```

#### Patterns enrichis

**Ou-pattern** (`|`) : matcher plusieurs valeurs :

```sh
match $x {
    1 | 2 | 3 => { echo "petit" }
    _ => { echo "autre" }
}
```

**Range** (`..`) : matcher un intervalle (utiliser des parenthèses en mode commande) :

```sh
match $x {
    (1..5) => { echo "bas" }
    (6..10) => { echo "moyen" }
    _ => { echo "haut" }
}
```

**Guard** (`if`) : binding + condition :

```sh
match $x {
    n if ($n > 100) => { echo "grand: $n" }
    n if ($n > 10) => { echo "moyen: $n" }
    _ => { echo "petit" }
}
```

### try / catch

Gestion d'erreurs. Le bloc `try` capture les erreurs (division par zéro, conversion ratée, fonction introuvable, etc.). La variable du `catch` contient le message d'erreur.

```sh
try {
    x = (1 / 0)
    echo "jamais affiché"
} catch $err {
    echo "erreur attrapée: $err"
}
```

```sh
try {
    x = (to_int "pas un nombre")
} catch $e {
    echo "conversion impossible: $e"
}
```

### If-expression

`if` peut être utilisé comme expression pour assigner une valeur conditionnellement :

```sh
x = if ($age >= 18) { "majeur" } else { "mineur" }
status = if ($count > 0) { "non vide" } else { "vide" }
```

### Opérateur ternaire

Syntaxe compacte pour les conditions en expression :

```sh
x = ($condition ? "oui" : "non")
label = (($count > 1) ? "éléments" : "élément")
```

## Fonctions

### Déclaration

```sh
fn greet(name) {
    echo "bonjour $name"
}

fn add(a b) {
    return $a + $b
}
```

Les paramètres sont séparés par des espaces dans les parenthèses.

### Paramètres optionnels

Un paramètre peut avoir une valeur par défaut avec `=` :

```sh
fn greet(name salut = "bonjour") {
    echo "$salut $name"
}

greet "Alice"            # bonjour Alice
greet "Bob" "salut"      # salut Bob
```

Les paramètres obligatoires doivent précéder les paramètres optionnels.

### Appel en contexte commande

```sh
greet Alice
```

La sortie de la fonction est affichée. Si la fonction utilise `return`, la valeur est formatée en texte.

### Appel en contexte expression

```sh
result = (add 3 5)
total = $x + (double $y)
```

Dans les parenthèses, l'appel retourne une valeur typée (entier, décimal, etc.).

### Portée

Les paramètres ont une portée locale : leur valeur est restaurée après l'appel. Les autres variables sont globales.

### Récursion

```sh
fn fact(n) {
    if $n <= 1 { return 1 }
    return $n * (fact $n - 1)
}
r = (fact 5)   # r = 120
```

`return` interrompt aussi les boucles `for` et `while` à l'intérieur d'une fonction.

### Closures (fonctions anonymes)

Les closures sont des fonctions sans nom, créées avec `fn(params) { body }` et assignables à une variable :

```sh
double = fn(x) { return $x * 2 }
(double 5)      # 10

# Passage en argument
fn apply(f x) {
    return (f $x)
}
r = (apply $double 7)   # 14

# typeof
(typeof $double)        # "fonction"
```

Les closures sont appelées comme des fonctions normales, par leur nom de variable (sans `$`) en contexte expression ou commande.

### Lambdas courtes

Syntaxe abrégée pour les closures avec `{|params| body}` :

```sh
double = {|x| return ($x * 2)}
echo (to_str (double 5))    # 10

add = {|a, b| return ($a + $b)}
echo (to_str (add 3 7))    # 10
```

Les lambdas sont particulièrement utiles dans les pipelines avec `each` et `where` :

```sh
[1, 2, 3] | each {|x| return ($x * 10)}    # [10, 20, 30]
[1, 2, 3, 4, 5] | where {|x| return ($x > 3)}  # [4, 5]
```

### Spread (`...`)

L'opérateur spread `...` déploie un tableau en arguments individuels :

```sh
args = ["hello", "world"]
echo ...$args              # hello world

fn add(a b) { return ($a + $b) }
nums = [3, 4]
r = (add ...$nums)         # 7

# Mélange avec d'autres arguments
rest = ["b", "c"]
echo "a" ...$rest "d"     # a b c d
```

Le spread fonctionne aussi dans les appels de fonctions en contexte expression :

```sh
params = [1, 2]
result = (add ...$params)
```

## Commentaires

Les lignes commençant par `#` sont ignorées. `#` peut aussi apparaître en fin de ligne :

```sh
# Ceci est un commentaire
x = 42   # commentaire en fin de ligne
```

## Ranges

```sh
(1..5)          # flux [1, 2, 3, 4, 5]
r = (1..10)     # assignation dans une variable
```

Les ranges sont inclusifs aux deux bornes et produisent un flux.

## Streams (flux)

Les opérations de stream se chaînent avec le pipe `|` :

### each

Exécute un bloc pour chaque élément. `$it` contient l'élément courant.

```sh
(1..5) | each { echo $it }
```

### where

Filtre les éléments selon une condition.

```sh
(1..10) | where ($it > 5)
```

### map

Transforme chaque élément.

```sh
(1..5) | map ($it * 2)
```

Avec une lambda :

```sh
[1, 2, 3] | map {|x| return ($x * 10)}    # [10, 20, 30]
```

### count

Compte les éléments du flux.

```sh
(1..10) | where ($it % 2 == 0) | count
```

### Chaînage

```sh
(1..100) | where ($it % 3 == 0) | map ($it * 2) | each { echo $it }
```

## Pipelines et redirections

### Pipe

```sh
echo "hello world" | cat
```

La sortie d'une commande est passée en entrée à la suivante. Dans les scripts, le texte reçu par pipe est accessible via la variable `$stdin` :

```sh
echo "hello" | echo $stdin     # hello
```

### Pipeline + fonctions

Quand une commande dans un pipeline correspond à une fonction (utilisateur, stdlib ou builtin), le flux d'entrée est automatiquement injecté comme premier argument. Cela permet d'utiliser les fonctions de liste directement dans les pipelines :

```sh
[1, 2, 3, 4, 5] | head 3       # → 1, 2, 3
[1, 2, 3, 4, 5] | tail 2       # → 4, 5
[1, 2, 3, 4, 5] | sum          # → 15
[10, 20, 30] | first            # → 10
[10, 20, 30] | last             # → 30
[1, 2, 3] | wc                  # → 3
[[1, 2], [3, 4]] | flatten      # → 1, 2, 3, 4
```

Le premier step du pipeline accepte des tableaux (`[...]`), des expressions entre parenthèses (`(1..10)`) ou des variables (`$arr`) :

```sh
(1..10) | where ($it > 5) | sum           # → 40
(1..20) | where ($it % 2 == 0) | head 3   # → 2, 4, 6
$data | sort | reverse                     # tri décroissant
```

Les builtins `sort`, `reverse`, `len` et les fonctions utilisateur fonctionnent aussi dans les pipelines.

### Pipeline dans les expressions

Un pipeline peut être utilisé comme une expression en l'entourant de parenthèses. Le résultat est la valeur produite par le dernier step :

```sh
r = ([3, 1, 2] | sort | first)         # r = 1
total = ([10, 20, 30] | sum)            # total = 60
top3 = ((1..100) | where ($it % 7 == 0) | head 3)  # [7, 14, 21]

echo (to_str ([5, 3, 1] | sort | sum))  # 9 — utilisable dans un appel
```

### Redirection

```sh
echo "contenu" -> /fichier.txt
echo "ajout" ->> /fichier.txt
```

`->` écrase le fichier, `->>` ajoute à la fin. L'opérateur `>` est réservé à la comparaison.

## Commandes shell intégrées

| Commande | Description |
|----------|-------------|
| `echo args...` | Affiche les arguments séparés par des espaces |
| `cat fichier` | Affiche le contenu d'un fichier |
| `cat` (sans arg) | Passe l'entrée du pipe |
| `ls [chemin]` | Liste les fichiers *(stdlib, implémentée en script)* |
| `ls -l [chemin]` | Format long : type, taille, date, nom |
| `cd chemin` | Change le répertoire courant |
| `pwd` | Affiche le répertoire courant |
| `rm fichier` | Supprime un fichier |
| `exit` | Quitte le shell |
| `source chemin` | Charge et exécute un fichier `.psh` |

## Source (import de fichiers)

Le mot-clé `source` charge et exécute un fichier `.psh`. Les fonctions et variables définies dans le fichier sont disponibles dans le scope courant :

```sh
source "/lib/utils.psh"
greet "Alice"               # appelle une fonction définie dans utils.psh

p = "/lib/config.psh"
source $p                   # le chemin peut être une variable
```

Le chemin est résolu par rapport au répertoire courant (`cwd`).

## Scripts exécutables

Quand une commande est inconnue (ni builtin, ni fonction utilisateur, ni stdlib), le shell cherche un fichier `<commande>.psh` dans :
1. Le répertoire courant (`cwd`)
2. `/bin/`

Si le script est trouvé, il est chargé et exécuté. Deux modes de fonctionnement :

### Script avec fonction nommée

Si le script définit une fonction du même nom que la commande, elle est appelée avec les arguments :

```sh
# /bin/greet.psh
fn greet(name) {
    echo "hello $name"
}
```

```sh
greet "Alice"           # → hello Alice
r = (greet "Bob")       # fonctionne aussi en expression
```

### Script avec `$args`

Les arguments sont toujours accessibles via la variable `$args` (un tableau). Le code top-level s'exécute directement :

```sh
# /bin/find.psh
path = (first $args)
for i, a in $args {
    if ($a == "--name") {
        pattern = $args[($i + 1)]
    }
}
echo "recherche de $pattern dans $path"
```

```sh
find . --name "toto.txt"    # → recherche de toto.txt dans .
```

### Priorité de résolution

| Priorité | Résolution |
|----------|-----------|
| 1 | Fonctions utilisateur |
| 2 | Builtins (echo, cd, cat, ...) |
| 3 | Fonctions stdlib (via namespace) |
| 4 | Script `<cmd>.psh` dans cwd ou `/bin/` |

## Flags et options

Les flags Unix sont supportés en mode commande. Ils sont passés comme arguments texte aux commandes et aux fonctions.

```sh
ls -l                          # format long
ls -l /home                    # format long d'un répertoire
cmd --verbose --output=file.txt
```

Les flags courts (`-l`, `-a`) et longs (`--verbose`, `--output=valeur`) sont reconnus. Les fonctions utilisateur les reçoivent comme des chaînes :

```sh
fn process(input flag) {
    if ($flag == "--upper") {
        return (upper $input)
    }
    return $input
}
process "hello" --upper    # HELLO
```

## Namespaces

Les fonctions intégrées sont organisées en namespaces : `str:`, `math:`, `map:`, `list:`, `fs:`. Le préfixe est optionnel tant qu'il n'y a pas de conflit avec une fonction utilisateur.

```sh
upper "hello"           # ok, pas de conflit
str:upper "hello"       # équivalent, avec namespace explicite

fn upper(s) { return "custom" }
upper "hello"           # appelle la fonction utilisateur
str:upper "hello"       # appelle toujours le builtin
```

Namespaces disponibles :
- `str:` — opérations sur les chaînes (upper, lower, trim, contains, split, join, etc.)
- `math:` — fonctions mathématiques (floor, ceil, round, sqrt, min, max, sort, etc.)
- `map:` — opérations sur les maps (keys, values, has_key)
- `list:` — opérations sur les listes (head, tail, wc, first, last, sum, flatten, zip)
- `fs:` — opérations filesystem (entries, ls)

Fonctions sans namespace : `len`, `typeof`, `to_int`, `to_float`, `to_str`, `push`, `pop`, `set`, `remove`.

### typeof

Retourne le nom du type d'une valeur sous forme de chaîne.

```sh
(typeof 42)         # "entier"
(typeof "hello")    # "chaîne"
(typeof [1, 2])     # "flux"
(typeof {a: 1})     # "map"
(typeof true)       # "booléen"
(typeof 3.14)       # "décimal"
```

### Conversions de type

```sh
(to_int "42")       # 42
(to_int 3.7)        # 3
(to_int true)       # 1
(to_float 42)       # 42.0
(to_float "3.14")   # 3.14
(to_str 42)         # "42"
(to_str true)       # "true"
```

## Fonctions intégrées

Toutes ces fonctions sont utilisables en commande (`upper "hello"`) et en expression (`(upper "hello")`). Le préfixe de namespace est optionnel (voir section Namespaces ci-dessus).

### len

Retourne la longueur d'une chaîne, le nombre d'éléments d'un tableau/flux, ou le nombre d'entrées d'une map.

```sh
(len "hello")       # 5
(len [1, 2, 3])     # 3
(len {a: 1, b: 2})  # 2
```

#### Fonctions de chaînes (`str:`)

### trim

Supprime les espaces en début et fin de chaîne.

```sh
(trim "  hello  ")  # "hello"
```

### upper

Convertit en majuscules.

```sh
(upper "hello")     # "HELLO"
```

### lower

Convertit en minuscules.

```sh
(lower "HELLO")     # "hello"
```

### contains

Teste si une chaîne contient une sous-chaîne. Retourne un booléen.

```sh
(contains "hello world" "world")  # true
```

### starts_with *(stdlib)*

Teste si une chaîne commence par un préfixe. Implémentée en script.

```sh
(starts_with "hello" "hel")  # true
```

### ends_with *(stdlib)*

Teste si une chaîne se termine par un suffixe. Implémentée en script.

```sh
(ends_with "hello" "llo")  # true
```

### replace

Remplace toutes les occurrences d'une sous-chaîne.

```sh
(replace "hello world" "world" "rust")  # "hello rust"
```

### substr

Extrait une sous-chaîne. Le troisième argument (longueur) est optionnel.

```sh
(substr "hello" 1 3)   # "ell"
(substr "hello" 2)     # "llo"
```

### split

Découpe une chaîne par un délimiteur. Retourne un flux.

```sh
(split "a,b,c" ",")    # flux [a, b, c]
(split "hello world" " ")
```

### join

Joint les éléments d'un flux avec un délimiteur. Retourne une chaîne.

```sh
(join (split "a,b,c" ",") "-")  # "a-b-c"
```

#### Fonctions de maps (`map:`)

### keys

Retourne les clés d'une map sous forme de flux.

```sh
m = {a: 1, b: 2}
(keys $m)           # [a, b]
```

### values

Retourne les valeurs d'une map sous forme de flux.

```sh
m = {x: 10, y: 20}
(values $m)         # [10, 20]
```

### has_key

Teste si une map contient une clé. Retourne un booléen.

```sh
m = {name: "Alice"}
(has_key $m "name")   # true
(has_key $m "age")    # false
```

## Indexation

L'opérateur `[]` permet d'accéder aux éléments par index ou par clé :

```sh
a = [10, 20, 30]
($a[0])              # 10 (tableau par index)

m = {name: "Alice"}
($m["name"])         # "Alice" (map par clé)

s = "hello"
($s[1])              # "e" (chaîne par index)

nested = [[1, 2], [3, 4]]
($nested[1][0])      # 3 (indexation chaînée)
```

### Accès par point

L'opérateur `.` est un raccourci pour accéder aux champs d'une map :

```sh
m = {name: "Alice", age: 30}
echo (to_str $m.name)       # Alice (équivalent à $m["name"])

# Chaînable pour les maps imbriquées
user = {addr: {city: "Paris"}}
echo (to_str $user.addr.city)  # Paris

# Mixable avec l'indexation
data = {items: [10, 20]}
echo (to_str $data.items[1])   # 20

# Fonctionne aussi dans l'interpolation de chaînes
echo "Bonjour $m.name"         # Bonjour Alice
```

## Mutation des collections

### push

Ajoute un élément à la fin d'un tableau.

```sh
a = [1, 2]
push $a 3           # a vaut [1, 2, 3]
```

### pop

Retire et affiche le dernier élément d'un tableau.

```sh
a = [1, 2, 3]
pop $a              # affiche 3, a vaut [1, 2]
```

### set

Modifie un élément par index (tableau) ou par clé (map). Pour une map, ajoute la clé si elle n'existe pas.

```sh
a = [1, 2, 3]
set $a 1 99         # a vaut [1, 99, 3]

m = {x: 1}
set $m "x" 42       # m vaut {x: 42}
set $m "y" 10       # m vaut {x: 42, y: 10}
```

### remove

Supprime un élément par index (tableau) ou par clé (map).

```sh
a = [1, 2, 3]
remove $a 1         # a vaut [1, 3]

m = {a: 1, b: 2}
remove $m "b"       # m vaut {a: 1}
```

## Fonctions mathématiques (`math:`)

### abs *(stdlib)*

Retourne la valeur absolue. Implémentée en script.

```sh
(abs -5)            # 5
(abs 3.14)          # 3.14
```

### min / max

Avec 2 arguments, retourne le plus petit / plus grand. Avec un tableau, retourne le min / max du tableau.

```sh
(min 3 7)           # 3
(max 3 7)           # 7
(min [5, 1, 3])     # 1
(max [5, 1, 3])     # 5
```

### floor / ceil / round

Convertit un décimal en entier par troncature, arrondi supérieur ou arrondi au plus proche.

```sh
(floor 3.7)         # 3
(ceil 3.2)          # 4
(round 3.5)         # 4
```

### sqrt

Retourne la racine carrée (toujours un décimal).

```sh
(sqrt 16)           # 4.0
(sqrt 2)            # 1.4142135623730951
```

### sort

Trie un tableau en ordre croissant.

```sh
(sort [3, 1, 2])                    # [1, 2, 3]
(sort ["banana", "apple", "cherry"]) # [apple, banana, cherry]
```

### reverse

Inverse un tableau ou une chaîne.

```sh
(reverse [1, 2, 3])  # [3, 2, 1]
(reverse "hello")    # "olleh"
```

## Fonctions de listes (`list:`)

Toutes scriptées en pocshell, utilisant les paramètres optionnels.

### head / tail

Retourne les n premiers / derniers éléments (par défaut 10).

```sh
(head [1, 2, 3, 4, 5] 3)   # [1, 2, 3]
(tail [1, 2, 3, 4, 5] 2)   # [4, 5]
(head [1, 2, 3])            # [1, 2, 3] (moins de 10 éléments)
```

### wc

Compte le nombre d'éléments.

```sh
(wc [1, 2, 3, 4])           # 4
```

### first / last

Retourne le premier / dernier élément.

```sh
(first [10, 20, 30])        # 10
(last [10, 20, 30])         # 30
```

### sum

Somme les éléments numériques.

```sh
(sum [1, 2, 3, 4, 5])       # 15
```

### flatten

Aplatit un tableau de tableaux.

```sh
(flatten [[1, 2], [3, 4]])  # [1, 2, 3, 4]
```

### zip

Combine deux tableaux en paires.

```sh
a = [1, 2]
b = [3, 4]
(zip $a $b)                  # [[1, 3], [2, 4]]
```

## Commentaires

```sh
# ceci est un commentaire
echo "hello"  # commentaire en fin de ligne
```

## Séparateurs d'instructions

Les instructions sont séparées par `;` ou par des sauts de ligne :

```sh
x = 1 ; y = 2 ; echo ($x + $y)
```

## Résumé de la syntaxe

```
instruction  = assignation | destruct | pipeline | if | for | while | fn | match | try | return
assignation  = IDENT '=' expr | IDENT ('+' | '-' | '*' | '/' | '%') '=' expr
pipeline     = étape ('|' étape)* redirection?
redirection  = '->' CIBLE | '->>' CIBLE
étape        = commande | expression | each | where | map | sort_by | count
commande     = NOM arg*
arg          = MOT | VAR | CHAÎNE | '(' expr ')' | '...' VAR
expression   = '(' expr ')'
valeur       = expression | tableau | map | littéral | null | VARIABLE | MOT | if_expr
tableau      = '[' (expr (',' expr)*)? ']'
map          = '{' (CLÉ ':' expr (',' CLÉ ':' expr)*)? '}'
postfix      = primaire ('[' expr ']' | '.' IDENT | '?.' IDENT)*
fn           = 'fn' NOM '(' params ')' bloc
native       = 'native' NOM '(' params ')'
closure      = 'fn' '(' params ')' bloc
lambda       = '{' '|' params '|' instruction* '}'
params       = (IDENT ('=' valeur)?)*
return       = 'return' expr?
break        = 'break'
continue     = 'continue'
match        = 'match' expr '{' (pattern '=>' bloc)* '}'
pattern      = expr | '_' | pattern '|' pattern | expr '..' expr | IDENT 'if' expr
try          = 'try' bloc 'catch' VAR bloc
if_expr      = 'if' '(' expr ')' '{' expr '}' 'else' '{' expr '}'
ternaire     = expr '?' expr ':' expr
null_coal    = expr '??' expr
is_check     = expr 'is' TYPE_NAME
in_check     = expr 'in' expr | expr 'not' 'in' expr
sort_by      = 'sort_by' '(' expr ')'
throw        = 'throw' expr
destruct_arr = '[' IDENT (',' IDENT)* (',' '...' IDENT)? ']' '=' expr
interp_str   = '"' (texte | '$' IDENT ('.' IDENT)* | '${' expr '}')* '"'
commentaire  = '#' .*
if           = 'if' condition bloc ('else' (if | bloc))?
condition    = expr                        # sans parenthèses obligatoires
for          = 'for' IDENT (',' IDENT)? 'in' valeur bloc
destruct     = ('[' IDENT (',' IDENT)* ']' | '{' IDENT (',' IDENT)* '}') '=' expr
while        = 'while' condition bloc
bloc         = '{' instruction* '}'
NOM          = IDENT | IDENT ':' IDENT    # namespaced
```

## Bibliothèque standard (stdlib)

Certaines fonctions sont implémentées en script pocshell et embarquées dans l'exécutable. Elles sont chargées automatiquement au démarrage et accessibles par leur nom court ou namespacé.

Fichiers sources :
- `src/stdlib/math.psh` : `abs` + déclarations natives (min, max, floor, ceil, round, sqrt, sort, reverse)
- `src/stdlib/str.psh` : `starts_with`, `ends_with` + déclarations natives (trim, trim_start, trim_end, upper, lower, contains, replace, substr, split, join, index_of, repeat, pad_left, pad_right, chars, regex_match, regex_find, regex_find_all, regex_replace, regex_split, regex_captures)
- `src/stdlib/map.psh` : déclarations natives (keys, values, has_key)
- `src/stdlib/list.psh` : `head`, `tail`, `wc`, `first`, `last`, `sum`, `flatten`, `zip` (entièrement scriptées)
- `src/stdlib/fs.psh` : `ls` (scriptée) + déclaration native (fs:entries)

### Déclarations `native`

Les fichiers `.psh` peuvent déclarer les fonctions implémentées en Rust avec le mot-clé `native`. Cela sert de documentation des signatures sans définir de corps :

```sh
native trim(s)
native split(s delim)

fn starts_with(s prefix) {
    return ((substr $s 0 (len $prefix)) == $prefix)
}
```

Les déclarations `native` sont ignorées à l'exécution — elles existent pour que chaque fichier `.psh` documente l'ensemble des fonctions de son namespace.

Les fonctions stdlib peuvent être masquées par des fonctions utilisateur de même nom. Dans ce cas, la version namespacée (`math:abs`, `str:starts_with`) reste accessible.

## Null et opérateurs associés

### Littéral null

```sh
x = null
```

`null` représente l'absence de valeur. `null` est falsy (considéré faux dans les conditions).

### Null coalescing (`??`)

Retourne la valeur de gauche si elle n'est pas `null`, sinon celle de droite :

```sh
name = null
display = ($name ?? "anonyme")   # → "anonyme"

age = 25
val = ($age ?? 0)                # → 25
```

### Optional chaining (`?.`)

Accède à un champ d'une map, retourne `null` si la valeur est `null` ou si le champ n'existe pas :

```sh
user = {name: "alice", age: 30}
echo ($user?.name)               # → alice
echo ($user?.email ?? "aucun")   # → aucun

x = null
echo ($x?.name ?? "none")        # → none
```

Se combine naturellement avec `??` :

```sh
config = null
port = ($config?.port ?? 8080)
```

### Opérateur `is`

Teste le type d'une valeur. Les noms de types sont : `int`, `float`, `str`, `bool`, `stream`, `map`, `fn`, `null`.

```sh
x = 42
if ($x is int) { echo "entier" }

y = "hello"
if ($y is str) { echo "chaîne" }

z = null
if ($z is null) { echo "null" }
```

### Fonction `typeof`

Retourne le nom du type sous forme de chaîne :

```sh
echo (typeof 42)       # → int
echo (typeof "hello")  # → str
echo (typeof null)     # → null
echo (typeof [1,2])    # → stream
echo (typeof true)     # → bool
```

## Fonctions string supplémentaires

### `starts_with` / `ends_with`

```sh
echo (starts_with "hello world" "hello")   # → true
echo (ends_with "hello world" "world")     # → true
echo (starts_with "hello" "xyz")           # → false
```

Aussi accessibles via le namespace : `str:starts_with`, `str:ends_with`.

## `sort_by` (pipe step)

Trie un tableau selon une expression évaluée pour chaque élément :

```sh
items = [{name: "charlie", age: 30}, {name: "alice", age: 25}, {name: "bob", age: 35}]
$items | sort_by ($it.age) | each { echo ($it.name) }
# → alice
# → charlie
# → bob

$items | sort_by ($it.name) | each { echo ($it.name) }
# → alice
# → bob
# → charlie
```

## Fonctions string complètes

### `index_of`

Retourne la position de la première occurrence d'une sous-chaîne, ou -1 si absente :

```sh
echo (index_of "hello world" "world")  # → 6
echo (index_of "hello" "xyz")          # → -1
```

### `repeat`

Répète une chaîne n fois :

```sh
echo (repeat "ab" 3)   # → ababab
echo (repeat "-" 20)   # → --------------------
```

### `pad_left` / `pad_right`

Complète une chaîne à gauche ou à droite jusqu'à la largeur donnée :

```sh
echo (pad_left "42" 5 "0")    # → 00042
echo (pad_right "hi" 5 ".")   # → hi...
echo (pad_left "abc" 8)       # → "     abc" (espace par défaut)
```

### `chars`

Éclate une chaîne en un tableau de caractères :

```sh
(chars "abc") | each { echo $it }
# → a
# → b
# → c
```

### `trim_start` / `trim_end`

Supprime les espaces en début ou fin de chaîne :

```sh
echo (trim_start "  hello  ")   # → "hello  "
echo (trim_end "  hello  ")     # → "  hello"
echo (trim "  hello  ")         # → "hello"
```

## Expressions régulières (regex)

Les fonctions regex utilisent la syntaxe des regex Rust (similaire à PCRE, sans lookaround). Accessibles aussi via le namespace `str:`.

### `regex_match`

Teste si la chaîne contient une correspondance :

```sh
echo (regex_match "hello123" "\d+")   # → true
echo (regex_match "hello" "\d+")      # → false
```

### `regex_find`

Retourne la première correspondance, ou `null` si aucune :

```sh
echo (regex_find "prix: 42€" "\d+")            # → 42
echo ((regex_find "hello" "\d+") ?? "rien")     # → rien
```

### `regex_find_all`

Retourne toutes les correspondances sous forme de tableau :

```sh
(regex_find_all "a1 b2 c3" "\d+") | each { echo $it }
# → 1
# → 2
# → 3
```

### `regex_replace`

Remplace toutes les correspondances :

```sh
echo (regex_replace "hello 123 world 456" "\d+" "X")
# → hello X world X
```

Les références de capture (`$1`, `$2`) sont supportées dans le remplacement :

```sh
echo (regex_replace "John Smith" "(\w+) (\w+)" "$2 $1")
# → Smith John
```

### `regex_split`

Découpe une chaîne selon un pattern regex :

```sh
(regex_split "un,,deux,,,trois" ",+") | each { echo $it }
# → un
# → deux
# → trois
```

### `regex_captures`

Retourne les groupes de capture sous forme de tableau (index 0 = correspondance complète) :

```sh
caps = (regex_captures "2024-01-15" "(\d{4})-(\d{2})-(\d{2})")
echo ($caps[0])   # → 2024-01-15
echo ($caps[1])   # → 2024
echo ($caps[2])   # → 01
echo ($caps[3])   # → 15
```

## Opérateur `in`

Teste l'appartenance d'un élément à une collection :

```sh
# dans un tableau
arr = [1, 2, 3]
if (2 in $arr) { echo "trouvé" }      # → trouvé

# dans une map (teste les clés)
user = {name: "alice", age: 30}
if ("name" in $user) { echo "oui" }   # → oui

# dans une chaîne (sous-chaîne)
if ("world" in "hello world") { echo "contient" }   # → contient
```

## Interpolation avancée `${expr}`

En plus de `$var` et `$var.field`, les chaînes entre guillemets doubles supportent `${expr}` pour évaluer une expression arbitraire :

```sh
a = 5
b = 3
echo "somme: ${$a + $b}"          # → somme: 8
echo "double: ${$a * 2}"          # → double: 10

name = "alice"
echo "upper: ${upper $name}"      # → upper: ALICE

user = {name: "bob"}
echo "hello ${upper $user.name}"  # → hello BOB
```

Les deux syntaxes se combinent librement : `"val=$x, calc=${$x + 1}"`.

## Lecture d'entrée (`read`)

La fonction `read` lit une ligne depuis l'entrée standard :

```sh
name = (read "Votre nom: ")
echo "Bonjour $name"

# sans prompt
line = (read)

# retourne null en fin de fichier (EOF)
input = (read "? ")
if ($input is null) { echo "fin" }
```

## Mode interactif

Le shell utilise `rustyline` pour un mode interactif confortable :

- **Historique** : flèches haut/bas pour naviguer, persisté dans `~/.pocshell/history.txt`
- **Édition de ligne** : curseur, Ctrl+A/E (début/fin), Ctrl+W (supprimer mot), Ctrl+U (supprimer ligne)
- **Ctrl+C** : annule la saisie en cours (sans quitter)
- **Ctrl+D** : quitte le shell
- **Blocs multilignes** : les accolades, parenthèses et crochets non fermés affichent `...` jusqu'à fermeture
- **Continuation** : un `\` en fin de ligne continue la saisie sur la ligne suivante

## JSON

### `json_parse`

Parse une chaîne JSON en valeur pocshell (map, tableau, int, float, bool, null) :

```sh
data = (json_parse '{"name":"alice","age":30,"tags":["dev","ops"]}')
echo ($data.name)       # → alice
echo ($data.age)        # → 30
echo ($data.tags[0])    # → dev
```

### `json_stringify`

Sérialise une valeur en chaîne JSON :

```sh
obj = {name: "bob", scores: [10, 20]}
echo (json_stringify $obj)
# → {"name":"bob","scores":[10,20]}
```

Aller-retour :

```sh
json = '{"x":42}'
echo (json_stringify (json_parse $json))   # → {"x":42}
```

## Nombres aléatoires

### `random`

Retourne un flottant aléatoire dans [0, 1) :

```sh
r = (random)
echo $r   # → 0.7324... (différent à chaque appel)
```

### `random_int`

Retourne un entier aléatoire dans [min, max] (bornes incluses) :

```sh
dice = (random_int 1 6)
echo $dice   # → un entier entre 1 et 6
```

## Itération clé-valeur sur une map

La boucle `for` avec deux variables itère sur les clés et valeurs d'une map :

```sh
user = {name: "alice", age: 30, role: "dev"}
for key, val in $user {
    echo "$key = $val"
}
# → name = alice
# → age = 30
# → role = dev
```

Sur un tableau, la première variable reçoit l'index (entier) :

```sh
for i, item in ["a", "b", "c"] {
    echo "$i: $item"
}
# → 0: a
# → 1: b
# → 2: c
```

## Opérateur `not in`

Complément de `in`, teste la non-appartenance :

```sh
arr = [1, 2, 3]
if (5 not in $arr) { echo "absent" }   # → absent

if ("xyz" not in "hello") { echo "pas trouvé" }   # → pas trouvé
```

## `sleep`

Attend le nombre de millisecondes donné :

```sh
sleep 1000       # attend 1 seconde
sleep 500        # attend 500 ms
```

## `throw`

Lève une erreur explicite, récupérable avec `try/catch` :

```sh
fn diviser a b {
    if ($b == 0) { throw "division par zéro" }
    return ($a / $b)
}

try {
    result = (diviser 10 0)
} catch e {
    echo "Erreur: $e"   # → Erreur: division par zéro
}
```

`throw` accepte toute expression :

```sh
throw ("erreur: valeur " + (to_str $x) + " invalide")
```

## Destructuring étendu (`...rest`)

Le destructuring de tableaux supporte `...` pour capturer le reste :

```sh
[premier, ...reste] = [1, 2, 3, 4, 5]
echo $premier     # → 1
echo $reste        # → [2, 3, 4, 5]

[a, b, ...tail] = [10, 20, 30, 40]
echo $a            # → 10
echo $b            # → 20
echo $tail         # → [30, 40]

# Si pas assez d'éléments, rest est un tableau vide
[x, y, ...z] = [1, 2]
echo (len $z)      # → 0
```

## `help`

Affiche l'aide intégrée des fonctions :

```sh
help                # → liste toutes les catégories
help "echo"         # → aide détaillée de echo
help "json_parse"   # → aide de json_parse
```

En mode interactif, `echo (help)` affiche toutes les fonctions disponibles.

## Commandes fichier

Commandes intégrées pour manipuler le système de fichiers virtuel :

| Commande | Description |
|----------|-------------|
| `cat <file>` | Affiche le contenu d'un fichier |
| `ls` / `ls -l` | Liste les fichiers (avec détails si `-l`) |
| `cd <dir>` | Change le répertoire courant |
| `pwd` | Affiche le répertoire courant |
| `mkdir <dir>` | Crée un répertoire |
| `touch <file>` | Crée un fichier vide (si inexistant) |
| `cp <src> <dst>` | Copie un fichier |
| `mv <src> <dst>` | Déplace/renomme un fichier |
| `rm <file>` | Supprime un fichier |

Fonctions FS disponibles en expression :

```sh
exists = (fs:exists "config.txt")  # bool
content = (fs:read "data.txt")     # chaîne
items = (fs:entries "/")           # tableau de maps {name, size, modified, type}
fs:write "out.txt" "contenu"       # écrit un fichier
fs:rm "old.txt"                    # supprime un fichier (retourne bool)
fs:mkdir "dossier"                 # crée un répertoire
```

## Scripts embarqués `/bin/`

Le shell embarque des scripts utilitaires dans `/bin/` au démarrage. Ils sont automatiquement mis à jour :

```sh
grep "pattern" "fichier.txt"   # cherche par regex dans un fichier
tree                           # liste les fichiers du répertoire courant
tree "/data"                   # liste les fichiers d'un répertoire
find "/"                       # liste tous les fichiers
```

Les commandes fichier (`rm`, `mkdir`, `touch`, `cp`, `mv`) sont aussi des scripts `/bin/` qui utilisent les primitives `fs:write`, `fs:rm` et `fs:mkdir`.

Ces scripts sont écrits en pocshell et peuvent être inspectés avec `cat /bin/grep.psh`.

## Lecture par lignes — `lines`

Itère sur les lignes d'un fichier (auto-close) :

```sh
for line in (lines "data.txt") {
    echo $line
}
```

## Fichiers ouverts — `open` / `readline` / `read_chunk` / `writeline` / `close`

Pour un contrôle fin, ouvrir un fichier explicitement :

```sh
f = (open "data.txt")          # mode "r" par défaut
f = (open "out.txt" "w")       # écriture (crée/écrase)
f = (open "log.txt" "a")       # ajout (append)
```

Lecture :

```sh
line = (readline $f)           # ligne suivante, null en fin de fichier
chunk = (read_chunk $f 1024)   # N caractères, null en fin de fichier
```

Écriture :

```sh
writeline $f "contenu"         # écrit une ligne (ajoute \n)
```

Fermeture (écrit sur le disque en mode "w"/"a") :

```sh
close $f
```

## Bloc `with` — fermeture automatique

Le bloc `with` ferme automatiquement le fichier à la fin du bloc :

```sh
with (open "data.txt") as f {
    line = (readline $f)
    echo $line
}
# f est fermé ici, même en cas de break/return

with (open "out.txt" "w") as f {
    writeline $f "hello"
    writeline $f "world"
}
# le fichier est écrit et fermé
```

Le `with` est la méthode recommandée : pas de risque d'oublier `close`.
