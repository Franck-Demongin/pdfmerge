# PDFMerge

PDFMerge est un outil Rust de fusion de PDF et d’images permettant de sélectionner et de réorganiser les pages de chaque PDF source. Les images JPG, PNG et WebP sont placées sur des feuilles A4, A3 ou SRA3 à 300 dpi. L’ordre défini par l’utilisateur est conservé.

L'application propose deux modes d'usage partageant le même moteur :

- une interface graphique Slint ;
- une interface en ligne de commande pour l'automatisation et les scripts.

## Fonctionnalités

- fusion de plusieurs PDF et images dans l'ordre des entrées sources ;
- ajout d'images `.jpg`, `.jpeg`, `.png` et `.webp` ;
- placement des images sur une feuille A4, A3 ou SRA3, avec une marge réglable (5 mm par défaut) et une résolution de référence de 300 dpi ;
- mise à l'échelle optionnelle des images et rotation optionnelle des images paysage ;
- réduction automatique des images qui dépassent la zone imprimable ;
- sélection de pages par source PDF : pages isolées, plages ascendantes ou descendantes, `$` pour la dernière page, et doublons ;
- réorganisation manuelle, suppression et duplication de sources dans l'interface graphique ;
- validation en direct de la syntaxe de sélection, avec message clair et nombre de pages résultant ;
- dossier de sortie par défaut dans le dossier de la première source et nom par défaut `fusion_AAAAMMJJ-HHMMSS.pdf` ;
- contrôle du fichier de sortie avec refus d'écrasement d'une source et confirmation d'écrasement pour un fichier existant ;
- barre de progression et exécution non bloquante ;
- rapport d'exécution affiché après fusion et exportable en texte ;
- tri naturel des fichiers lorsqu'un dossier est passé en source ;
- conservation des dimensions, de l'orientation des pages PDF et des attributs hérités par les pages.

## Syntaxe de sélection

La même grammaire est utilisée en CLI et dans l'interface graphique.

| Sélection | Signification |
|-----------|---------------|
| vide | toutes les pages |
| `3` | la page 3 |
| `1,3,5` | pages 1, 3 et 5 dans cet ordre |
| `3-6` | pages 3 à 6 |
| `6-3` | pages 6 à 3 dans cet ordre |
| `$` | la dernière page |
| `1-$` | toutes les pages |
| `3-$` | pages 3 jusqu'à la dernière |

Exemples :

```sh
pdfmerge "a.pdf[3-6,1]" "b.pdf[1-3,51-$]"
```

Les numéros hors limites sont refusés avec un message clair.

## Usage en ligne de commande

```sh
pdfmerge                    # lance la GUI sans argument
pdfmerge document.pdf
pdfmerge photo.jpg
pdfmerge "a.pdf[3-6,1]" "b.pdf[1-3,51-$]"
pdfmerge -o sortie.pdf a.pdf photo.png
pdfmerge --scale-images --page-size A3 --margin 10 photo.jpg
pdfmerge --rotate-images --scale-images photo-paysage.jpg
pdfmerge --report rapport.txt a.pdf photo.webp
pdfmerge -d dossier -n fusion a.pdf b.pdf
pdfmerge --dry-run a.pdf b.pdf
pdfmerge -f -q sortie-existante.pdf a.pdf b.pdf
```

Options disponibles :

- `-o, --output` : fichier de sortie complet ;
- `-d, --output-dir` : dossier de sortie ;
- `-n, --name` : nom du fichier de sortie ;
- `--margin <MM>` : marge d’impression des images, 5 mm par défaut ;
- `--page-size <A4|A3|SRA3>` : taille de feuille pour les images, A4 par défaut ;
- `--scale-images` : ajuste les images à la zone imprimable ;
- `--rotate-images` : tourne les images paysage de 90° avant mise à l’échelle ;
- `--report <CHEMIN>` : écrit le rapport d’exécution en texte ;
- `-f, --force` : écrase la sortie existante ;
- `--dry-run` : affiche le plan sans écrire le fichier ;
- `-q, --quiet` : sortie silencieuse ;
- `-v, --verbose` : sortie détaillée ;
- `--gui` : force le lancement de l'interface graphique.

Codes de sortie :

| Code | Signification |
|------|---------------|
| `0` | succès |
| `1` | usage incorrect |
| `2` | sélection invalide |
| `3` | fichier PDF ou image illisible, chiffré, corrompu ou source introuvable |
| `4` | sortie refusée ou impossible à écrire |

## Usage de l'interface graphique

L'interface graphique est lancée automatiquement sans argument. Elle permet de :

- ajouter des fichiers et dossiers PDF ou images ;
- réordonner, supprimer et dupliquer des sources ;
- saisir une sélection de pages par source PDF avec validation ;
- régler la feuille, la marge, la mise à l'échelle et la rotation des images ;
- choisir la sortie avec un champ unique, le sélecteur de fichier de l'OS ou la sortie automatique ;
- suivre la progression et rester réactive pendant la fusion ;
- consulter le rapport d'exécution et l'enregistrer en texte ;
- ouvrir le fichier ou le dossier obtenu après un succès ;
- confirmer ou annuler l'écrasement d'un fichier existant.

## Comportement de la sortie

Sans option explicite, le fichier de sortie est créé dans le dossier de la première source. Le nom par défaut suit le format `fusion_AAAAMMJJ-HHMMSS.pdf`, avec un horodatage en heure locale au moment de la fusion. Dans la GUI, la valeur est pré-remplie et reste modifiable tant que l'utilisateur n'en modifie pas le champ.

Si le fichier de sortie existe déjà :

- en CLI, l'opération échoue avec le code `4`, sauf avec `--force` ;
- en GUI, une boîte de dialogue demande confirmation.

La sortie ne peut pas écraser une source, même avec `--force`.

Les sources sont recherchées sans récursion dans les dossiers. Les extensions `.pdf`, `.jpg`, `.jpeg`, `.png` et `.webp` sont reconnues sans tenir compte de la casse. Les noms sont triés par ordre alphabétique naturel.

Les images sont placées sur une feuille portrait. Leur taille physique est dérivée de 300 dpi. Sans mise à l’échelle, une image conserve sa taille native, mais elle est toujours réduite si elle dépasse la zone imprimable. Les PDFs conservent leur taille et leur orientation d’origine.

## Compilation depuis les sources

Prérequis :

- Rust stable ≥ 1.85 avec l'édition 2024 ;
- les dépendances de développement Slint sur Linux.

Sur Ubuntu :

```sh
sudo apt-get update
sudo apt-get install -y \
  libfontconfig1-dev \
  libfreetype6-dev \
  libx11-dev \
  libxkbcommon-dev \
  libwayland-dev
```

Compilation :

```sh
cargo build --release -p pdfmerge-app --bin pdfmerge
```

Le binaire se trouve ensuite à `target/release/pdfmerge` sur Linux, soit `target/release/pdfmerge.exe` sur Windows.

Exécution en développement :

```sh
cargo run -p pdfmerge-app
cargo run -p pdfmerge-app -- --help
```

## Qualité et tests

Le dépôt contient des tests unitaires et d'intégration pour le cœur et le comportement CLI.

```sh
cargo fmt --check
cargo clippy -- -D warnings
cargo test
```

Tests ciblés :

```sh
cargo test -p pdfmerge-core
cargo test -p pdfmerge-core --test images
cargo test -p pdfmerge-app --test cli
```

## Publication GitHub

Le dépôt publie des binaires Linux et Windows via GitHub Actions. Lorsqu'un tag `v*` est poussé :

1. une version Windows est compilée et attachée à la release ;
2. une version Linux est compilée et attachée à la même release ;
3. des notes de version sont générées à partir de l'historique Git.

Tag attendu pour une nouvelle version, par exemple :

```sh
git tag v0.1.0
git push origin main v0.1.0
```

## Documentation et contexte

- `doc/cahier-des-charges-pdfmerge.md` : spécification fonctionnelle complète ;
- `doc/prompt-refonte-gui-pdfmerge.md` : guide de conception et refonte de l'interface ;
- `QWEN.md` : contexte de développement, structure et conventions du projet.

## Licence

Ce projet est distribué sous licence MIT.
