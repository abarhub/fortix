# Langage de script pocshell

## Types

| Type | Exemple | Description |
|------|---------|-------------|
| Entier | `42`, `-7` | Entier signé 64 bits (i64) |
| Décimal | `3.14`, `-0.5` | Flottant 64 bits (f64) |
| Chaîne | `"hello"`, `'raw'` | Guillemets doubles (interpolation) ou simples (littéral) |
| Booléen | `true`, `false` | |
| Flux | `[1, 2, 3]` | Séquence de valeurs, produit par les ranges et `split` |

La promotion de type est automatique : un calcul mixte entier/décimal produit un décimal.

## Variables

```sh
name = "Alice"
x = 42
result = ($x + 10)
```

Accès avec `$` : `$name`, `$x`. L'interpolation fonctionne dans les chaînes à guillemets doubles : `"bonjour $name"`.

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
if ($x > 0) {
    echo "positif"
} else {
    echo "négatif ou nul"
}
```

Chaînage possible avec `else if` :

```sh
if ($x > 0) {
    echo "positif"
} else if ($x == 0) {
    echo "nul"
} else {
    echo "négatif"
}
```

### for

Itération sur un range :

```sh
for i in (1..10) {
    echo $i
}
```

### while

```sh
x = 10
while ($x > 0) {
    echo $x
    x = ($x - 1)
}
```

## Fonctions

### Déclaration

```sh
fn greet(name) {
    echo "bonjour $name"
}

fn add(a b) {
    return ($a + $b)
}
```

Les paramètres sont séparés par des espaces dans les parenthèses.

### Appel en contexte commande

```sh
greet Alice
```

La sortie de la fonction est affichée. Si la fonction utilise `return`, la valeur est formatée en texte.

### Appel en contexte expression

```sh
result = (add 3 5)
total = ($x + (double $y))
```

Dans les parenthèses, l'appel retourne une valeur typée (entier, décimal, etc.).

### Portée

Les paramètres ont une portée locale : leur valeur est restaurée après l'appel. Les autres variables sont globales.

### Récursion

```sh
fn fact(n) {
    if ($n <= 1) { return 1 }
    return ($n * (fact ($n - 1)))
}
r = (fact 5)   # r = 120
```

`return` interrompt aussi les boucles `for` et `while` à l'intérieur d'une fonction.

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

La sortie d'une commande est passée en entrée à la suivante.

### Redirection

```sh
echo "contenu" > /fichier.txt
echo "ajout" >> /fichier.txt
```

`>` écrase le fichier, `>>` ajoute à la fin.

## Commandes shell intégrées

| Commande | Description |
|----------|-------------|
| `echo args...` | Affiche les arguments séparés par des espaces |
| `cat fichier` | Affiche le contenu d'un fichier |
| `cat` (sans arg) | Passe l'entrée du pipe |
| `ls` | Liste les fichiers du répertoire courant |
| `cd chemin` | Change le répertoire courant |
| `pwd` | Affiche le répertoire courant |
| `rm fichier` | Supprime un fichier |
| `exit` | Quitte le shell |

## Fonctions intégrées (chaînes et flux)

Toutes ces fonctions sont utilisables en commande (`upper "hello"`) et en expression (`(upper "hello")`).

### len

Retourne la longueur d'une chaîne ou le nombre d'éléments d'un flux.

```sh
(len "hello")       # 5
(len (1..10))       # 10
```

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

### starts_with

Teste si une chaîne commence par un préfixe.

```sh
(starts_with "hello" "hel")  # true
```

### ends_with

Teste si une chaîne se termine par un suffixe.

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
instruction  = assignation | pipeline | if | for | while | fn | return
assignation  = IDENT '=' expression
pipeline     = étape ('|' étape)* redirection?
étape        = commande | expression | each | where | map | count
commande     = NOM arg*
expression   = '(' expr ')'
fn           = 'fn' NOM '(' params ')' bloc
return       = 'return' expression?
if           = 'if' condition bloc ('else' (if | bloc))?
for          = 'for' IDENT 'in' range bloc
while        = 'while' condition bloc
bloc         = '{' instruction* '}'
```
