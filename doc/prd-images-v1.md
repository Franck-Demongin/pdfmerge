# PRD — Sources images et mise en page 300 dpi (v1)

> Statut : validé (décisions A–F + rotation des images paysage).
> Implémentation : phases 0–6 réalisées ; validation visuelle de la GUI à effectuer sur un poste graphique.
> Périmètre : ajout des images JPG/PNG/WebP, marge d’impression, taille de feuille, mise à l’échelle des images, rotation optionnelle des images paysage, rapport d’exécution.
> Hors périmètre v1 : HEIC, mise à l’échelle des PDFs, mosaïque, rotation manuelle à un angle arbitraire, recadrage, aperçu.

---

## 1. Contexte

PDFMerge ne sait aujourd’hui fusionner que des PDF. L’objectif est d’accepter aussi des images comme sources, en les plaçant sur des feuilles de format d’impression standard, avec une résolution de référence de 300 dpi et une marge de sécurité.

Cette v1 doit rester simple et prévisible :

- une image = une page PDF ;
- une seule image par page ;
- pas de mosaïque ;
- pas de transformation des pages PDF existantes ;
- pas de HEIC.

Les PDFs continuent d’être fusionnés exactement comme en `0.2.2`, avec leurs dimensions et orientations d’origine.

---

## 2. Objectifs et non-objectifs

### 2.1 Objectifs

1. Accepter des images `.jpg`, `.jpeg`, `.png`, `.webp` en plus des PDFs.
2. Placer chaque image sur une feuille A4, A3 ou SRA3, en portrait.
3. Utiliser 300 dpi comme résolution d’impression de référence.
4. Respecter une marge de sécurité réglable, 5 mm par défaut.
5. Proposer une option de mise à l’échelle des images.
6. Proposer une option de rotation des images paysage vers le portrait.
7. Toujours réduire une image qui dépasserait la zone imprimable, même si la mise à l’échelle est décochée.
8. Produire un rapport d’exécution consultable dans l’interface et exportable en texte.
9. Conserver le comportement PDF actuel, sans régression.

### 2.2 Non-objectifs v1

- HEIC/HEIF.
- Mise à l’échelle, rotation ou recadrage des pages PDF.
- Mosaïque ou combinaison de plusieurs images sur une feuille.
- Aperçu des pages ou miniatures.
- Recadrage manuel, choix manuel de l’orientation de la feuille, rotation manuelle à un angle arbitraire.
- Conservation des profils ICC, des métadonnées EXIF complètes, des images animées.
- Édition, OCR, compression avancée, signature.

---

## 3. Analyse de l’existant

### 3.1 Architecture actuelle

| Élément | Fichier | Constat | Impact |
|---|---|---|---|
| API publique | `crates/pdfmerge-core/src/lib.rs` | `SourceEntry`, `MergeRequest`, `MergeReport`, `Progress` | Ajout de `LayoutOptions`, extension du rapport |
| Fusion | `crates/pdfmerge-core/src/merge.rs` | Charge des PDF, résout les sélections, copie les pages | Ajout d’une branche « image » |
| Sources | `crates/pdfmerge-core/src/sources.rs` | Filtre `.pdf` uniquement | Généralisation aux extensions image |
| Sélection | `crates/pdfmerge-core/src/page_spec.rs` | Sélection de pages PDF | Inchangé ; non applicable aux images |
| Sortie | `crates/pdfmerge-core/src/output.rs` | Sortie PDF, anti-écrasement, écriture atomique | Réutilisé tel quel |
| Erreurs | `crates/pdfmerge-core/src/error.rs` | Erreurs PDF/sources | Ajout d’erreurs image/layout |
| CLI | `crates/pdfmerge-app/src/cli.rs` | Preflight `lopdf` uniquement | Preflight polymorphe + options |
| GUI | `crates/pdfmerge-app/src/gui.rs` | Sources supposées PDF | État image, options de mise en page, rapport |
| UI | `crates/pdfmerge-app/ui/main.slint` | Liste de sources PDF, sortie en deux champs, modal d’écrasement | Carte Options, champ de sortie unique, modal rapport, badge image |
| Composants | `crates/pdfmerge-app/ui/components.slint` | Pas de checkbox réutilisable, pas de champ de sortie | Checkbox, select, champ de sortie avec croix et sélecteur OS |
| CI | `.github/workflows/ci.yml` | Ubuntu + Windows, pas de dépendance native image | Aucun changement lourd attendu |

### 3.2 Points d’extension

- `sources.rs` est le point unique de filtrage : c’est là que doivent être déclarées les extensions supportées.
- `merge.rs` sépare déjà chargement, import et écriture : l’ajout d’une page image s’insère naturellement dans la boucle d’assemblage.
- La GUI exécute déjà la fusion dans un thread et publie la progression via `invoke_from_event_loop` : le rapport pourra suivre le même canal.
- L’écriture atomique existante (fichier temporaire puis `rename`) protège déjà contre les sorties partielles.

### 3.3 Limites à lever

- `sources.rs` ignore tout ce qui n’est pas `.pdf`.
- `cli.rs` ouvre chaque source avec `lopdf` : une image échouerait.
- `gui.rs` crée un `SourceState` à partir de `lopdf::Document` : il faut un modèle polymorphe.
- `SourceRow` ne distingue pas PDF et image ; le champ « Pages » doit être neutralisé pour une image.
- `MergeReport` ne contient pas assez d’informations pour le rapport demandé.

---

## 4. Décisions de conception

### 4.1 Formats supportés

Extensions reconnues, insensibles à la casse :

- `.jpg`
- `.jpeg`
- `.png`
- `.webp`

Le crate `image` est déjà présent transitivement dans le projet. Il sera ajouté en dépendance directe du cœur avec uniquement les codecs nécessaires :

- `jpeg`
- `png`
- `webp`

Cela limite la taille du binaire et la surface d’attaque. **Aucun autre format n’est accepté en v1** : pas de GIF, pas de TIFF, pas de BMP. Ces formats pourront être ajoutés plus tard sans changer l’architecture.

Les images animées (WebP animé) utilisent la première image et produisent un avertissement dans le rapport.

### 4.2 Unités et tailles de feuille

Le PDF travaille en points : `1 pt = 1/72 in`.
Conversion : `mm → pt = mm × 72 / 25.4`.
À 300 dpi : `1 px = 72 / 300 = 0.24 pt`.

| Format | Dimensions mm | Dimensions pt | Pixels @300 dpi |
|---|---|---|---|
| A4 | 210 × 297 | 595,276 × 841,890 | 2480 × 3508 |
| A3 | 297 × 420 | 841,890 × 1190,551 | 3508 × 4961 |
| SRA3 | 320 × 450 | 907,087 × 1275,591 | 3780 × 5315 |

Zone imprimable avec marge `m` :
`largeur = feuille_largeur − 2m`, `hauteur = feuille_hauteur − 2m`.

Avec la marge par défaut de 5 mm :

| Format | Zone imprimable mm | Zone imprimable pt | Pixels @300 dpi |
|---|---|---|---|
| A4 | 200 × 287 | 566,929 × 813,543 | 2362 × 3390 |
| A3 | 287 × 410 | 813,543 × 1162,205 | 3390 × 4842 |
| SRA3 | 310 × 440 | 878,740 × 1247,244 | 3661 × 5197 |

La feuille est toujours en **portrait**. Aucune option paysage en v1.

### 4.3 Taille physique d’une image

La résolution de référence est fixée à **300 dpi**, indépendamment des métadonnées DPI du fichier source.

```
largeur_naturelle_pt  = pixels_largeur  × 72 / 300
hauteur_naturelle_pt  = pixels_hauteur  × 72 / 300
```

L’orientation EXIF est appliquée avant le calcul : une photo portrait stockée en paysage avec orientation 90° est traitée comme portrait, et ses pixels sont effectivement tournés dans le PDF.

### 4.4 Rotation optionnelle des images paysage

Une option dédiée, **décochée par défaut**, permet d’adapter les images paysage à une feuille portrait.

Règle, appliquée **après l’orientation EXIF et avant le calcul de taille/échelle** :

- si l’option est cochée et que `largeur > hauteur`, l’image est tournée de **90° dans le sens horaire** ;
- les dimensions sont échangées ;
- une image portrait ou carrée n’est jamais tournée ;
- le redimensionnement et la réduction obligatoire s’appliquent ensuite normalement.

Si l’option est décochée, l’image conserve son sens d’origine : une image paysage reste paysage sur la page portrait, avec des marges haute et basse importantes.

La rotation est une rotation des **pixels** : aucune rotation de matrice n’est nécessaire dans le PDF. Le rapport indique la rotation appliquée (`0°` ou `90°`).

### 4.5 Règles de placement

Soit `Z` la zone imprimable.

1. **Mise à l’échelle décochée**
   - l’image est placée à sa taille naturelle ;
   - si elle dépasse `Z` sur au moins une dimension, elle est réduite du facteur
     `min(Z.largeur / image.largeur, Z.hauteur / image.hauteur)`, ratio conservé ;
   - elle n’est jamais agrandie.
2. **Mise à l’échelle cochée**
   - l’image est réduite ou agrandie pour occuper le maximum de `Z`, ratio conservé
     (`contain`) ;
   - aucun recadrage.
3. Dans les deux cas :
   - l’image est centrée horizontalement et verticalement dans `Z` ;
   - la marge est respectée sur les quatre côtés ;
   - la rotation éventuelle a déjà été appliquée selon la règle 4.4.

### 4.6 Résolution des pixels embarqués

Pour éviter d’embarquer des pixels inutiles :

- si les pixels de l’image dépassent la taille d’affichage à 300 dpi, l’image est
  redimensionnée vers le bas avant encodage ;
- si l’image est plus petite que la zone d’affichage, elle n’est **pas** agrandie
  en pixels : le lecteur PDF interpolera ;
- le DPI effectif est calculé et reporté :

```
dpi_effectif = pixels_affiches / (taille_affichage_pt / 72)
```

Un avertissement est ajouté si `dpi_effectif < 200`.

### 4.7 Encodage dans le PDF

Stratégie v1, volontairement simple :

| Source | Encodage PDF | Remarque |
|---|---|---|
| JPEG | JPEG ré-encodé qualité 90 | Pas de passe-plat en v1, pour gérer simplement orientation et redimensionnement |
| PNG opaque | Flate RGB | Sans perte |
| PNG avec alpha | Flate RGB + `SMask` | Transparence conservée |
| WebP opaque | JPEG qualité 90 | Taille maîtrisée |
| WebP avec alpha | Flate RGB + `SMask` | Transparence conservée |

Toutes les images sont normalisées en RGB 8 bits. Les images 16 bits sont converties en 8 bits avec un avertissement dans le rapport.

Les profils ICC et les espaces CMYK ne sont pas conservés en v1 : conversion en sRGB. Cette limite est documentée dans le rapport et le README ; elle ne fait pas l’objet d’une détection fichier par fichier.

Le passe-plat JPEG pourra être ajouté ultérieurement comme optimisation de taille, sans changer le comportement fonctionnel.

### 4.8 PDFs

Les PDFs sources conservent exactement leur géométrie actuelle :

- `MediaBox`, `CropBox`, `Rotate` et ressources héritées matérialisés comme aujourd’hui ;
- aucune mise à l’échelle, même si la feuille choisie est A4 et que le PDF est en A3 ;
- la taille de feuille et la marge ne s’appliquent qu’aux images.

C’est une décision explicite v1 : l’option « mise à l’échelle des PDFs » est reportée.

### 4.9 Ordre des sources

L’ordre des entrées reste l’ordre de production :

- un PDF produit ses pages sélectionnées ;
- une image produit une page ;
- les types peuvent être mélangés librement dans la liste.

Exemple : `a.pdf[1-2]`, `photo.jpg`, `b.pdf[3]` produit 4 pages dans cet ordre.

### 4.10 Marge : validation

- Valeur par défaut : **5,0 mm**.
- Valeur autorisée : `0 ≤ m < min(largeur_feuille, hauteur_feuille) / 2`.
- Une marge nulle est acceptée.
- Une marge trop grande produit une erreur de validation explicite, en CLI et en GUI.
- Les décimales sont acceptées (point ou virgule à la saisie), avec une précision de 0,1 mm.

---

## 5. Exigences fonctionnelles

### 5.1 Sources

| ID | Exigence | Priorité |
|---|---|---|
| REQ-SRC-01 | Accepter les fichiers `.jpg`, `.jpeg`, `.png`, `.webp`, insensibles à la casse | Must |
| REQ-SRC-02 | Un dossier est développé en PDFs et images, non récursivement, tri naturel | Must |
| REQ-SRC-03 | Une image est une source d’une seule page | Must |
| REQ-SRC-04 | Le champ de sélection de pages est désactivé pour une image | Must |
| REQ-SRC-05 | Une sélection de pages fournie en CLI pour une image est une erreur explicite (code 2) | Must |
| REQ-SRC-06 | Une image illisible ou corrompue est signalée clairement (code 3) | Must |
| REQ-SRC-07 | Les fichiers non supportés sont ignorés lors de l’expansion d’un dossier | Must |
| REQ-SRC-08 | Pour une image dans la zone de staging : champ de sélection de pages désactivé. Réorganisation par glisser-déposer, duplication et suppression disponibles | Must |

### 5.2 Mise en page

| ID | Exigence | Priorité |
|---|---|---|
| REQ-LAY-01 | Marge réglable, défaut 5 mm | Must |
| REQ-LAY-02 | Taille de feuille A4 (défaut), A3, SRA3 | Must |
| REQ-LAY-03 | Résolution d’impression fixe à 300 dpi | Must |
| REQ-LAY-04 | Option « mise à l’échelle des images », décochée par défaut | Must |
| REQ-LAY-05 | Réduction obligatoire des images dépassant la zone imprimable | Must |
| REQ-LAY-06 | Ratio d’image toujours conservé, jamais de recadrage | Must |
| REQ-LAY-07 | Image centrée dans la zone imprimable | Must |
| REQ-LAY-08 | Les PDFs ne sont pas redimensionnés | Must |
| REQ-LAY-09 | Feuille en portrait uniquement | Must |
| REQ-LAY-10 | Orientation EXIF appliquée aux pixels et aux dimensions | Must |
| REQ-LAY-11 | Option « rotation des images paysage », décochée par défaut : rotation 90° horaire avant redimensionnement | Must |

### 5.3 Rapport

| ID | Exigence | Priorité |
|---|---|---|
| REQ-REP-01 | Générer un rapport texte après une fusion réussie | Must |
| REQ-REP-02 | Afficher le rapport dans une modal scrollable | Must |
| REQ-REP-03 | Permettre l’enregistrement du rapport en `.txt` | Must |
| REQ-REP-04 | Inclure les options de mise en page utilisées | Must |
| REQ-REP-05 | Inclure les détails par image : dimensions, échelle, DPI effectif, encodage | Must |
| REQ-REP-06 | Inclure les avertissements (orientation, DPI faible, conversion) | Must |
| REQ-REP-07 | En CLI, écrire le rapport si `--report <chemin>` est fourni | Should |

---

## 6. Exigences non fonctionnelles

| ID | Exigence |
|---|---|
| NFR-01 | Aucun `unwrap`/`expect` sur des données externes |
| NFR-02 | Pas de `panic` sur image corrompue, dimensions absurdes ou fichier tronqué |
| NFR-03 | Limite de sécurité avant décodage : dimensions maximales et nombre de pixels |
| NFR-04 | Décodage séquentiel, une image à la fois, libération après écriture |
| NFR-05 | Écriture atomique conservée |
| NFR-06 | La GUI reste réactive pendant la fusion |
| NFR-07 | `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` passent |
| NFR-08 | CI Ubuntu et Windows inchangée fonctionnellement |
| NFR-09 | Compatibilité du comportement PDF existant |
| NFR-10 | Aucun changement du format de sortie : toujours un PDF |

Limites proposées :

- dimensions maximales : 20 000 × 20 000 px ;
- nombre de pixels maximal : 200 mégapixels ;
- taille de fichier image maximale : 200 Mo ;
- au-delà : erreur explicite, pas de décodage.

---

## 7. Expérience utilisateur

### 7.1 Interface graphique

#### Fenêtre

La taille par défaut est augmentée pour accueillir la nouvelle carte « Options » :

- taille préférée : **1000 × 860 px** ;
- taille minimale : **760 × 640 px**.

Ces valeurs pourront être ajustées après vérification visuelle, sans descendre sous la taille minimale.

#### Organisation générale

Trois cartes verticales, dans cet ordre :

1. **Sources**
2. **Options**
3. **Sortie**

Puis la barre d’actions et la barre de statut existantes.

#### Carte « Options »

Nouvelle carte compacte placée entre « Sources » et « Sortie » :

- **Feuille** : liste déroulante (`select`) `A4`, `A3`, `SRA3`, `A4` par défaut ;
- **Marge** : champ numérique, suffixe `mm`, défaut `5`, validation en direct ;
- **Mise à l’échelle des images** : case à cocher / interrupteur, décoché par défaut ;
- **Rotation des images paysage** : case à cocher / interrupteur, décoché par défaut ;
- indication statique : `Résolution d’impression : 300 dpi`.

Disposition compacte sur deux lignes :

- ligne 1 : `Feuille` + `Marge` ;
- ligne 2 : les deux cases à cocher.

Une aide courte rappelle les règles :

> « Sans mise à l’échelle, l’image garde sa taille à 300 dpi. Elle est toujours réduite si elle dépasse la zone imprimable. »
>
> « Avec la rotation, les images paysage sont tournées de 90° pour mieux occuper une page portrait. »

#### Liste des sources

- Badge `PDF` ou `IMAGE`.
- Pour un PDF : nombre de pages et champ de sélection comme aujourd’hui.
- Pour une image :
  - badge `IMAGE` ;
  - dimensions affichées, par exemple `4032 × 3024` ;
  - champ « Pages » désactivé ;
  - réorganisation par glisser-déposer disponible ;
  - duplication disponible ;
  - suppression disponible ;
  - statut : `Image · 4032 × 3024` ou message d’erreur.
- Un fichier image illisible est marqué en rouge, avec le message du décodeur.

#### Barre de statut

Format enrichi :

- `3 sources · 12 pages PDF + 4 images · prêtes`
- `Aucune source · Ajoutez des PDF ou des images.`

#### Dialogue d’ajout

Filtres proposés :

- `Documents et images` (`pdf`, `jpg`, `jpeg`, `png`, `webp`)
- `PDF` (`pdf`)
- `Images` (`jpg`, `jpeg`, `png`, `webp`)

Le dialogue dossier accepte les deux types.

#### Carte « Sortie » — champ unique

Les deux champs « Dossier » et « Fichier », ainsi que le bouton « Parcourir… » séparé, sont remplacés par **un seul champ de sortie**.

Le champ :

- est pré-rempli avec le chemin de sortie automatique dès l’ajout de la première source, tant que l’utilisateur ne l’a pas modifié ;
- accepte la saisie directe d’un chemin complet, d’un chemin relatif ou d’un simple nom de fichier ;
- ouvre le sélecteur de fichier de l’OS via un bouton intégré (icône dossier) ;
- possède une croix `×` à droite, affichée uniquement quand le champ est non vide ;
- est vidable : la croix remet le champ à vide et réactive la sortie automatique ;
- affiche un texte d’aide (placeholder) quand il est vide, par exemple
  `Sortie automatique : /photos/fusion_20260115-143210.pdf`.

Tant que le champ n’a pas été modifié manuellement, son contenu suit les changements de sources. Une modification manuelle ou une sélection via le dialogue OS le rend explicite. La croix le remet en mode automatique.

Le champ conserve la saisie brute. Un texte d’aide sous le champ affiche le chemin résolu avant la fusion, par exemple `→ /photos/resultat.pdf`.

Résolution de la valeur :

| Contenu du champ | Comportement |
|---|---|
| Vide | Sortie automatique : dossier de la première source, nom horodaté si l’option est active, sinon `fusion.pdf` |
| Nom simple (`resultat.pdf`) | Placé dans le dossier de sortie par défaut |
| Chemin relatif (`./exports/resultat.pdf`) | Résolu depuis le dossier de sortie par défaut |
| Chemin absolu | Utilisé tel quel |
| Sélection via le dialogue OS | Chemin absolu du fichier choisi |

Dans tous les cas, l’extension `.pdf` est ajoutée si elle est absente.

L’option **Horodater le fichier** est conservée dans la carte « Sortie ». Elle ne s’applique qu’à la sortie automatique : elle est désactivée dès qu’un chemin explicite est saisi ou sélectionné.

Le sélecteur OS utilise `rfd::FileDialog::save_file()` avec le filtre PDF, en proposant le nom courant et le dossier courant.

#### Modal de rapport

- s’ouvre automatiquement après une fusion réussie ;
- panneau scrollable, texte monospace ;
- boutons `Enregistrer…`, `Fermer` ;
- `Enregistrer…` ouvre un dialogue `rfd` avec un nom par défaut
  `rapport_AAAAMMJJ-HHMMSS.txt` ;
- l’enregistrement se fait dans un thread, l’UI affiche un statut de succès ou d’erreur.

Aucun toast n’est nécessaire en v1 : les conflits de mosaïque n’existent plus.

### 7.2 CLI

Nouvelles options :

| Option | Défaut | Description |
|---|---|---|
| `--margin <MM>` | `5` | Marge d’impression en millimètres |
| `--page-size <A4\|A3\|SRA3>` | `A4` | Format de feuille pour les images |
| `--scale-images` | désactivé | Ajuste les images à la zone imprimable |
| `--rotate-images` | désactivé | Tourne les images paysage de 90° avant mise à l’échelle |
| `--report <CHEMIN>` | absent | Écrit le rapport texte après succès |
| `--dry-run` | — | Affiche le plan, sans écrire le PDF ni le rapport |

Les options existantes (`-o`, `-d`, `-n`, `-f`, `-q`, `-v`, `--gui`) restent inchangées.

Exemples :

```sh
pdfmerge photo.jpg
pdfmerge --margin 10 --page-size A3 --scale-images photo.jpg scan.pdf
pdfmerge --rotate-images --scale-images --page-size A3 photo-paysage.jpg
pdfmerge --report rapport.txt "a.pdf[1-3]" photo1.png photo2.webp
pdfmerge --dry-run --scale-images --page-size SRA3 ./assets/
```

Sortie `--dry-run` : une ligne par source, avec dimensions et placement prévu, puis la sortie cible. Le rapport complet n’est pas écrit.

---

## 8. Conception du cœur

### 8.1 Types publics proposés

```text
PaperSize      : A4 | A3 | SRA3
LayoutOptions  : paper_size, margin_mm, scale_images, rotate_landscape_images
SourceKind     : Pdf | Image
ImageReport    : pixel_width, pixel_height, orientation, rotation_applied,
                 displayed_width_pt, displayed_height_pt, scale_factor,
                 effective_dpi, encoding
MergeReport    : output, page_count, pdf_page_count, image_page_count,
                 started_at, duration, items, warnings
```

`LayoutOptions::default()` = `{ A4, 5.0, false, false }`
(`scale_images` et `rotate_landscape_images` décochés).

`MergeRequest` n’est pas modifié dans un premier temps : les options sont passées à une nouvelle fonction.

```text
merge(request, progress)                         // comportement PDF actuel
merge_with_layout(request, &LayoutOptions, progress)
```

`merge` délègue à `merge_with_layout` avec les options par défaut. Les tests existants restent valides.

### 8.2 Modules

```text
crates/pdfmerge-core/src/
├── geometry.rs     # mm/pt/dpi, PaperSize, zone imprimable, fit/contain
├── image_source.rs # probe, décodage, orientation, alpha, downscale
├── image_pdf.rs    # XObject image, SMask, flux de contenu, page
├── report.rs       # rendu texte déterministe
├── merge.rs        # dispatch PDF/image, assemblage, écriture
├── sources.rs      # extensions supportées, SourceKind
└── error.rs        # ImageDecode, UnsupportedImage, InvalidLayout
```

`geometry`, `report` et le calcul de placement sont des fonctions pures, testables sans I/O.

### 8.3 Algorithme de fusion

1. Valider la requête et le chemin de sortie.
2. Pour chaque source, dans l’ordre :
   - PDF : charger, vérifier le chiffrement, résoudre la sélection ;
   - image : sonder les dimensions et l’orientation, vérifier les limites.
3. Calculer le nombre total de pages de sortie :
   `pages PDF sélectionnées + nombre d’images`.
4. Créer le document cible.
5. Pour chaque source :
   - PDF : importer les pages sélectionnées comme aujourd’hui ;
   - image : décoder, appliquer l’orientation EXIF, appliquer la rotation
     90° optionnelle, redimensionner si nécessaire, encoder, créer l’objet
     image et la page.
6. Mettre à jour la progression à chaque page produite.
7. Construire l’arbre `/Pages`, le catalogue, puis écrire atomiquement.
8. Construire le rapport à partir des informations collectées.

### 8.4 Création d’une page image

Pour chaque image :

1. décoder l’image ;
2. appliquer l’orientation EXIF ;
3. si l’option de rotation est active et `largeur > hauteur`, tourner de 90°
   dans le sens horaire et échanger les dimensions ;
4. calculer la taille naturelle en points ;
5. appliquer la règle de mise à l’échelle ;
6. centrer dans la zone imprimable ;
7. calculer la taille cible en pixels ;
8. redimensionner ;
9. encoder en JPEG ou Flate ;
10. créer le dictionnaire image :
   - `/Type /XObject`, `/Subtype /Image`
   - `/Width`, `/Height`
   - `/ColorSpace /DeviceRGB`
   - `/BitsPerComponent 8`
   - `/Filter /DCTDecode` ou `/FlateDecode`
   - `/SMask` si alpha
8. créer le flux de contenu :
   `q <largeur> 0 0 <hauteur> <x> <y> cm /Im0 Do Q`
9. créer la page avec `MediaBox` = feuille, `CropBox` identique, `Resources` contenant l’XObject.

L’orientation EXIF et la rotation optionnelle sont appliquées aux pixels :
aucune rotation n’est nécessaire dans la matrice PDF.

### 8.5 Gestion des erreurs

Nouvelles variantes :

- `MergeError::InvalidLayout { message }`
- `MergeError::ImageDecode { path, message }`
- `MergeError::ImageTooLarge { path, width, height }`

Politique v1 : toute source invalide fait échouer la fusion avant écriture, comme aujourd’hui. Le fichier de sortie n’est jamais partiel.

---

## 9. Rapport

### 9.1 Format

Texte UTF-8, versionné, lisible dans un terminal et dans une police monospace.

Exemple :

```text
PDFMerge report v1
Date: 2026-01-15T14:32:10+01:00
Options: feuille=A4 (210 x 297 mm), marge=5.0 mm, dpi=300,
         echelle_images=non, rotation_images_paysage=non

Sortie: /photos/fusion_20260115-143210.pdf
Pages: 5 | PDF: 2 | Images: 3 | Taille: 1.8 Mo | Duree: 0.9 s

Sources:
1. scan.pdf | PDF | 10 pages | selection 1-2
   -> pages 1-2 (taille d'origine conservee)
2. photo.jpg | IMAGE | 4032 x 3024 | orientation 1 | rotation 0
   -> page 3 | affichee 200.0 x 150.0 mm | echelle 58.6 % | 300 dpi | JPEG q90
3. logo.png | IMAGE | 800 x 400 | orientation 1 | alpha
   -> page 4 | affichee 67.7 x 33.9 mm | echelle 100 % | 300 dpi | Flate RGBA
4. petite.webp | IMAGE | 600 x 400 | orientation 1
   -> page 5 | affichee 50.8 x 33.9 mm | echelle 100 % | 300 dpi | JPEG q90

Limites:
- profils ICC et CMYK non conserves (conversion sRGB)

Avertissements:
- aucune

Note: petite.webp n’est pas agrandie en pixels, son DPI effectif est calcule.
```

### 9.2 Contenu minimal

- version du rapport ;
- horodatage et durée ;
- options de mise en page ;
- chemin de sortie, nombre de pages, taille du fichier ;
- une entrée par source ;
- pour les images : dimensions pixels, orientation EXIF, rotation appliquée,
  taille affichée, échelle, DPI effectif, encodage, alpha ;
- pour les PDFs : page count, sélection, pages produites ;
- avertissements.

### 9.3 Génération et export

- `report::render(&MergeReport, &LayoutOptions) -> String` ;
- le rapport est généré dans le worker de fusion ;
- la GUI le stocke et l’affiche dans la modal ;
- l’export utilise `rfd::FileDialog::save_file()` puis `fs::write` ;
- la CLI écrit le rapport si `--report` est fourni ;
- en cas d’échec de fusion, le rapport n’est pas produit ; seule l’erreur est affichée.

---

## 10. Plan de migration

### Phase 0 — Cadrage (0,5 j)

- prendre acte du PRD validé et des décisions de la section 14 ;
- ajouter `image` en dépendance workspace avec les features `jpeg`, `png`, `webp` ;
- vérifier la compilation et le MSRV.

### Phase 1 — Géométrie et options (1,5 j)

- `geometry.rs` : `PaperSize`, conversions mm/pt, zone imprimable, validation de marge, `contain`, centrage, règle de rotation paysage ;
- `LayoutOptions` avec `Default` ;
- `merge_with_layout` additif, `merge` conservé ;
- tests unitaires : conversions, zones imprimables, marges invalides, calcul d’échelle.

### Phase 2 — Sources et pages images (3 j)

- `sources.rs` : extensions PDF + images, `SourceKind`, expansion de dossier ;
- `image_source.rs` : sonde, orientation, limites, décodage, redimensionnement ;
- `image_pdf.rs` : XObject, JPEG/Flate, `SMask`, page, matrice de placement ;
- `merge.rs` : dispatch PDF/image, progression ;
- erreurs dédiées ;
- tests d’intégration : image seule, mélange PDF/image, alpha, orientation EXIF, rotation paysage, réduction, agrandissement.

### Phase 3 — CLI (1 j)

- options `--margin`, `--page-size`, `--scale-images`, `--rotate-images`, `--report` ;
- preflight polymorphe ;
- erreurs de sélection sur image ;
- `--dry-run` enrichi ;
- tests `assert_cmd`.

### Phase 4 — GUI (2,5 j)

- carte « Options » avec select de feuille, champ de marge et deux cases à cocher ;
- composants checkbox et champ de sortie ;
- `SourceRow` avec type image et champ Pages désactivé ;
- duplication et suppression disponibles pour les images ;
- refonte de la carte « Sortie » en un champ unique avec croix, sélecteur OS et résolution des chemins ;
- augmentation de la taille de fenêtre ;
- filtres du dialogue d’ajout ;
- statuts et compteurs mixtes ;
- branchement de `merge_with_layout`.

### Phase 5 — Rapport et export (1,5 j)

- `report.rs` ;
- modal scrollable ;
- bouton `Enregistrer…` avec `rfd` ;
- écriture CLI `--report` ;
- test de rendu golden ;
- test d’export.

### Phase 6 — Durcissement et documentation (1 j)

- limites de sécurité images ;
- messages d’erreur ;
- README et cahier des charges mis à jour ;
- `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` ;
- vérification manuelle sur Linux et Windows.

**Total estimé : 11 à 13 jours-homme.**

Chaque phase doit être compilable et livrable indépendamment. La phase 2 est le cœur fonctionnel ; les phases 3 à 5 sont des interfaces.

---

## 11. Risques et mitigations

| Risque | P | I | Mitigation | Résiduel |
|---|---:|---:|---|---|
| Image très grande, mémoire ou temps de décodage | 2 | 3 | Sonde avant décodage, limites px/fichier, décodage séquentiel, redimensionnement ciblé | Faible |
| Bombe de décompression | 2 | 3 | Vérifier dimensions et limites avant allocation, erreurs explicites | Faible |
| PDF de sortie trop volumineux | 3 | 2 | Réduction à 300 dpi, JPEG q90 pour photos, Flate pour PNG/alpha, rapport de taille | Moyen |
| Orientation EXIF mal appliquée | 2 | 2 | Utiliser l’orientation du décodeur `image`, tests avec orientation 90/180/270/miroir | Faible |
| Rotation paysage mal comprise (photo affichée couchée) | 2 | 2 | Option décochée par défaut, libellé explicite, rapport indiquant la rotation appliquée | Faible |
| Couleurs ICC/CMYK dégradées | 2 | 2 | Normalisation RGB8, avertissement, hors périmètre détaillé v1 | Faible |
| Régression PDF | 1 | 3 | `merge` conservé, tests existants en garde-fou, aucun changement de la branche PDF | Faible |
| Rupture API pour les tests/appelants | 2 | 2 | API additive, `LayoutOptions::default`, `merge` délègue | Faible |
| UI inadaptée au mélange PDF/image | 2 | 1 | Modèle polymorphe, badge, champ Pages désactivé, statuts distincts | Faible |
| Ambiguïté du champ de sortie unique | 2 | 1 | Règles de résolution explicites, placeholder de sortie automatique, croix de vidage, tests manuels | Faible |
| WebP animé inattendu | 1 | 1 | Première frame + avertissement rapport | Faible |
| Rapport trop verbeux ou instable | 2 | 1 | Format versionné, tri stable, test golden | Faible |
| Dépendance `image` et CI Windows | 1 | 2 | Aucun codec natif, features limitées, déjà présent dans le lock | Faible |

---

## 12. Tests et critères d’acceptation

### 12.1 Tests unitaires

- conversions mm → pt et px → pt ;
- dimensions des trois formats et zones imprimables avec marge 0, 5, 10 ;
- rejet d’une marge supérieure à la demi-dimension ;
- `contain` : portrait, paysage, carré, image plus petite, image plus grande ;
- rotation paysage : paysage tourné, portrait inchangé, carré inchangé, échange des dimensions ;
- centrage ;
- calcul du DPI effectif ;
- rendu du rapport avec données fixes.

### 12.2 Tests d’intégration cœur

- une image seule produit un PDF d’une page ;
- mélange PDF + image dans l’ordre ;
- image paysage sur A4 portrait, rotation décochée ;
- image paysage sur A4 portrait, rotation cochée : dimensions échangées ;
- image portrait avec rotation cochée : non tournée ;
- carré avec rotation cochée : non tourné ;
- image plus grande que la zone imprimable, échelle décochée : réduction ;
- image plus petite, échelle cochée : agrandissement ;
- image plus petite, échelle décochée : taille native ;
- PNG avec alpha : `SMask` présent et page valide ;
- orientation EXIF 90° : dimensions visuelles correctes ;
- format non supporté : erreur claire ;
- image corrompue : erreur sans fichier de sortie ;
- PDF existant inchangé : dimensions et rotation identiques aux tests actuels.

### 12.3 Tests CLI

- `pdfmerge photo.jpg` ;
- options de marge et de feuille ;
- `--scale-images` ;
- `--rotate-images` ;
- `--report` écrit un fichier non vide ;
- sélection `[...]` sur une image → code 2 ;
- image corrompue → code 3 ;
- dossier mixte trié naturellement ;
- `--dry-run` n’écrit ni PDF ni rapport.

### 12.4 Tests manuels GUI

- la fenêtre s’ouvre à la taille préférée et reste utilisable à la taille minimale ;
- les cartes `Sources`, `Options`, `Sortie` sont visibles et dans le bon ordre ;
- le select de feuille propose A4/A3/SRA3 et A4 est sélectionné par défaut ;
- le champ de marge accepte `5`, `5.0`, `5,0`, rejette une valeur trop grande ;
- les deux cases à cocher sont décochées par défaut et leur état est bien transmis à la fusion ;
- le champ de sortie accepte un nom simple, un chemin relatif et un chemin absolu ;
- le bouton dossier ouvre le sélecteur OS et remplit le champ ;
- la croix vide le champ et réactive la sortie automatique avec placeholder ;
- l’option d’horodatage est désactivée quand un chemin explicite est saisi ;
- une image peut être réordonnée, dupliquée et supprimée ; son champ Pages reste désactivé ;
- le rapport s’ouvre en modal et s’enregistre en `.txt`.

### 12.5 Critères d’acceptation

1. Photo 4032 × 3024, A4, marge 5 mm, échelle décochée, rotation décochée : affichée 200 × 150,0 mm, centrée, DPI effectif 300.
2. Même photo, rotation cochée : tournée de 90°, affichée 200 × 266,7 mm, centrée, DPI effectif 300.
3. Carré 1000 × 1000, A4, marge 5 mm :
   - échelle décochée : 84,7 × 84,7 mm ;
   - échelle cochée : 200 × 200 mm ;
   - rotation cochée : inchangé, car l’image n’est pas paysage.
4. Photo 6000 × 4000, A4, marge 5 mm : 200 × 133,3 mm avec rotation décochée ; 191,3 × 287,0 mm avec rotation cochée (image tournée en 4000 × 6000, ajustée en hauteur).
5. Petite image 600 × 400, échelle cochée, rotation décochée : 200 × 133,3 mm, DPI effectif inférieur à 300 et reporté.
6. Petite image 600 × 400, rotation cochée :
   - échelle décochée : 33,9 × 50,8 mm (taille native tournée) ;
   - échelle cochée : 191,3 × 287,0 mm.
7. PNG 500 × 500 avec transparence : page A4, image 42,3 × 42,3 mm, transparence conservée.
8. A3 marge 10 mm : zone imprimable 277 × 400 mm.
9. SRA3 marge 5 mm : zone imprimable 310 × 440 mm.
10. Un PDF A3 non mis à l’échelle conserve exactement sa `MediaBox` A3.
11. Le rapport contient les options, les sources, la rotation appliquée et les avertissements, et s’enregistre en `.txt`.
12. Les tests PDF existants passent sans modification.
13. Le champ de sortie unique permet la saisie directe, l’ouverture du sélecteur OS et le vidage par la croix ; vide, il utilise la sortie automatique.
14. Une image peut être réordonnée, dupliquée et supprimée ; son champ Pages reste désactivé.
15. La fenêtre s’ouvre en 1000 × 860 px et reste utilisable en 760 × 640 px.
16. `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` passent sur Ubuntu et Windows.

---

## 13. Documentation à mettre à jour

- `README.md` : formats supportés, options, exemples, rapport.
- `doc/cahier-des-charges-pdfmerge.md` : ajout du périmètre images v1, mise à jour des fonctionnalités et des limites.
- `QWEN.md` : contexte du dépôt, nouveaux modules, conventions.
- Aide CLI `--help` : descriptions des nouvelles options.
- Notes de version : fonctionnalités, limites, non-objectifs.

---

## 14. Décisions validées

| Sujet | Décision |
|---|---|
| Formats v1 | JPG/JPEG, PNG, WebP uniquement ; pas de GIF, TIFF ni BMP |
| HEIC | reporté |
| Mise à l’échelle PDF | reportée |
| Mosaïque | reportée |
| Défaut mise à l’échelle images | décochée |
| Défaut rotation images paysage | décochée |
| Feuille par défaut | A4 portrait |
| Marge par défaut | 5,0 mm |
| Marge nulle | autorisée |
| Orientation de feuille | portrait uniquement |
| Rotation des images | option 90° horaire pour les paysage, avant redimensionnement |
| Recadrage | aucun |
| Staging des images | champ Pages désactivé ; réorganisation, duplication et suppression disponibles |
| Champ de sortie | pré-rempli avec le chemin automatique, modifiable ; la croix le vide et repasse en sortie automatique |
| Chemins relatifs | résolus depuis le dossier de la première source |
| Horodatage | appliqué uniquement à la sortie automatique ; désactivé dès qu’un chemin explicite est présent |
| Passe-plat JPEG | non en v1 |
| Qualité JPEG | 90 |
| DPI de référence | 300, non réglable |
| Encodage PNG/alpha | Flate + SMask |
| Encodage WebP opaque | JPEG q90 |
| Encodage WebP alpha | Flate + SMask |
| Couleur | RGB8, sRGB, ICC ignoré |
| Politique d’erreur | abandon avant écriture |
| Rapport | produit en v1, affiché en modal, exportable en texte |
| Rapport en cas d’échec | non produit en v1 |
| Nom du rapport | `rapport_AAAAMMJJ-HHMMSS.txt` |
| Persistance des réglages | non en v1 |

---

## 15. Livraison

La v1 est considérée terminée lorsque :

- les images JPG/PNG/WebP peuvent être ajoutées en CLI et en GUI ;
- la marge, la feuille, la mise à l’échelle et la rotation des images paysage sont opérationnelles ;
- les images trop grandes sont toujours réduites ;
- les PDFs conservent leur comportement actuel ;
- le rapport est consultable et exportable ;
- les tests et lints passent sur Ubuntu et Windows ;
- la documentation est à jour.

HEIC, la mise à l’échelle des PDFs et la mosaïque feront l’objet de PRD ultérieurs.
