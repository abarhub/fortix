# pocshell — État du projet

## Implémenté

- **Types** : Int, Float, Str, Bool, Array, Map, Fn, Null
- **Contrôle de flux** : if/else, for, while, match, try/catch, throw, break/continue, return
- **Fonctions** : fonctions nommées, closures, destructuring (...rest), +=/-=/*=
- **Chaînes** : interpolation `${expr}`, triple-quotes `"""..."""` / `'''...'''`
- **Opérateurs** : in, not in, is null, ??, ?.
- **File I/O** : open/readline/read_chunk/writeline/close, lines, with...as
- **FS natif** : fs:exists, fs:read, fs:write, fs:rm, fs:mkdir, fs:entries
- **Pipe** : `|` entre commandes, `$stdin`, redirections `>` / `>>`
- **Scripts /bin/** : ls, cat, cp, mv, rm, mkdir, touch, grep, tree, find, help
- **Stdlib** : math, string, list, regex, json, random
- **REPL** : multi-ligne (accolades, parenthèses, crochets, `\`), historique, complétion
- **382 tests**

## À faire

| # | Fonctionnalité | Difficulté | Description |
|---|----------------|------------|-------------|
| 1 | Date/heure | Facile | Fonctions time:now, time:format, opérations sur les dates |
| 2 | HTTP fetch | Difficile | Requêtes HTTP basiques (GET, POST) |
| 3 | Boot comme shell réel | Difficile | PATH, variables d'environnement, exécution de binaires natifs |
