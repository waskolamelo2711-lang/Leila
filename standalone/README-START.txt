SANDBAR ULTIMATE - VERSION AUTONOME WINDOWS x64

CE QUE TU AS
- Un seul moteur autonome : VIctory-SandBar, dont la base integre deja Foxhound.
- Aucun launcher Leila.
- Aucun fichier du jeu inclus. Le paquet utilise ton propre game_scarlett_master.exe.
- Profil de depart prudent : Series S, DLSS coupe, Frame Generation coupee, limite a 30 FPS.
- Gestion specifique aux PC de 16 Go : le script SandBar ajuste automatiquement les fenetres memoire et reduit les travailleurs de compilation.

INSTALLATION
1. Extrais tout le contenu du paquet dans un dossier fixe, par exemple C:JeuxSandBar. Evite de deplacer ce dossier apres le premier lancement.
2. Double-clique sur Play-SandBar.cmd.
3. La premiere fois, choisis ton propre game_scarlett_master.exe.
4. Appuie ensuite sur Play-SandBar.cmd pour les parties suivantes.

PIPELINES : PAS DE PRECHAUFFAGE COMPLET A CHAQUE DEMARRAGE
Le jeu traduit les shaders et cree les pipelines au fur et a mesure de leur premiere utilisation. Le moteur conserve ces caches.
Apres une fermeture normale du jeu, le script prepare uniquement les pipelines effectivement utilises pendant cette session (warm --used). Les pipelines deja prepares sont conserves et ne sont pas reconstruits inutilement. Sur 16 Go de RAM, cette etape utilise deux travailleurs.
Il n'y a pas de precompilation integrale bloquante avant chaque partie. Le premier passage dans une nouvelle zone ou apres une mise a jour du pilote peut encore provoquer des saccades. Un changement du traducteur ou du pilote peut necessiter de nouveaux pipelines.

SECURITE
Le binaire est compile depuis le code source public epingle dans SOURCE.txt. Le workflow de compilation met a jour Microsoft Defender, scanne le paquet, et bloque la publication si Defender signale une nouvelle detection. SHA256SUMS.txt permet de verifier l'empreinte du moteur.
Un resultat Defender propre est un controle utile, pas une garantie mathematique d'absence de tout logiciel malveillant. Ne desactive pas Defender et n'ajoute pas d'exclusion antivirus pour ce paquet.

A SAVOIR
- Le profil est volontairement conservateur pour 8 Go de VRAM et 16 Go de RAM.
- Foxhound/SandBar peut encore presenter des textures tardives ou manquantes sur certaines scenes. Ce paquet ne promet pas une image parfaite ni 30 FPS reels constants.
- Pour le ReBAR SandBar, il faut Windows 11 24H2 ou plus recent, un GPU RTX 30 ou plus recent et Re-Size BAR active. Sans cette fonction, le moteur doit rester sur son chemin de memoire standard.
- Les caches et les journaux sont stockes dans %LOCALAPPDATA%\SandBar.
- Le code est sous GPL-3.0-or-later. Consulte LICENSE.txt.

Ne remplace pas et ne modifie pas les fichiers de ton jeu.
