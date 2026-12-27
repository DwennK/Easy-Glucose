# Performances de l’historique dans Easy Glucose 2.4.2

Comparaison avec la v2.4.1 sur le même Mac Apple Silicon, sous macOS 27.3 avec Rust 1.100.1. Les valeurs des tableaux sont des médianes en millisecondes, de la v2.4.1 vers la v2.4.2. Une valeur plus petite indique une opération plus rapide.

## Synchronisation locale

| Durée | Réponse identique | Correction | Nouvelle mesure |
|---|---:|---:|---:|
| 90 jours | 2,972 → 0,018 | 2,919 → 0,807 | 2,474 → 0,724 |
| 365 jours | 7,772 → 0,018 | 7,689 → 0,929 | 7,306 → 0,895 |
| 730 jours | 16,496 → 0,019 | 15,825 → 1,022 | 14,666 → 0,917 |
| 1 825 jours | 31,500 → 0,018 | 31,827 → 1,290 | 31,551 → 1,226 |

Chaque cycle inclut deux copies de l’état envoyé à l’interface, la recherche de la dernière mesure connue, la fusion et la persistance SQLite. Le scénario sans changement rejoue les 1 440 dernières mesures. Le scénario de correction modifie la dernière de ces mesures. Le scénario d’ajout insère une mesure à la minute suivante. Chaque scénario démarre par un passage de chauffe. Les transactions conservent le chiffrement et le réglage SQLite FULL.

## Disponibilité des données

| Durée | Premières mesures | Lecture complète | Agrégation sur 30 jours |
|---|---:|---:|---:|
| 90 jours | 26,411 → 0,624 | 26,411 → 26,023 | 1,011 → 0,990 |
| 365 jours | 107,261 → 0,673 | 107,261 → 104,786 | 1,019 → 0,988 |
| 730 jours | 216,748 → 0,693 | 216,749 → 209,002 | 1,140 → 0,985 |
| 1 825 jours | 528,418 → 0,765 | 528,418 → 522,156 | 0,999 → 0,982 |

La v2.4.1 fournissait les premières mesures à la fin du chargement. La v2.4.2 envoie un aperçu après avoir lu les deux journées UTC les plus récentes. Elle continue ensuite à charger le reste en mémoire. Le chronomètre de l’aperçu s’arrête dans le service, avant le rendu de la fenêtre. Les statistiques et les exports attendent les données complètes.

L’agrégation de référence mesure uniquement le calcul de deux périodes de 30 jours sur le même tableau trié. Elle sert de contrôle. Elle exclut la préparation des données, la détection des habitudes, le rendu et les files de travail.

Sur cinq ans, la copie isolée d’un état passe de 2 424 125 à 41 nanosecondes. Le nouvel état partage ses journées avec le précédent. Les tests vérifient la stabilité des anciennes données, le traitement des corrections et l’absence de nouvelle écriture pour un historique inchangé.

## Reproduire les mesures

Depuis la racine du dépôt avec le tag v2.4.1 disponible, exécuter `python3 scripts/perf/compare.py`. Le script exporte le tag dans un dossier temporaire. Il compile les deux versions séparément avec `cargo test --locked --release`, contrôle leur identité et alterne l’ordre de passage des trois paires de mesures.

Les données sont synthétiques, à raison d’une mesure par minute et avec conservation illimitée. Les quatre volumes vont de 129 600 à 2 628 000 mesures. Les bases et les clés de test sont isolées. La première exécution de chaque opération sert de chauffe. Chaque série prend la médiane de 21 copies, 9 cycles par type de réponse, 3 lectures et 7 agrégations. Les tableaux présentent la médiane des trois séries par version.

Ces résultats locaux dépendent de la machine et du cache disque. Ils excluent le réseau, le trousseau système, les notifications, le GPU et la consommation électrique. Ils ne mesurent ni le lancement complet de l’application ni le délai de mise à jour du capteur.
