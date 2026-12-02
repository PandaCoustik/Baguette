# Baguette

Bot autonome pour Windows x64. Un clic sur l’icône Baguette ouvre la console. Le clic droit permet aussi de redémarrer ou de quitter le bot. Lance **DEMARRER.cmd** pour démarrer le bot en arrière-plan et ouvrir son administration locale. La carte **Bot Discord** du menu de New Pandora ouvre la même interface. L’exécutable seul peut aussi être lancé en console. Fermer la page ou Pandora laisse le bot en fonctionnement. Un clic sur l’icône Pandora Discord, près de l’horloge Windows ou sous la flèche des icônes masquées, ouvre la console dans ton navigateur par défaut.

## Première connexion

1. Dans le [portail développeur Discord](https://discord.com/developers/applications), crée une application et active **Server Members Intent** dans Bot, puis copie son token.
2. Dans **Connexion**, saisis le token et, pour Image Gen, une clé API OpenAI autorisée à utiliser le modèle image. Teste et enregistre, puis utilise le lien d’installation. Sélectionne ton serveur et actualise la connexion.
3. Autorise le bot à voir les salons choisis, écrire, joindre des fichiers, consulter l’historique, créer des fils publics et écrire dedans. Pour l’XP, autorise la gestion des rôles et l’épinglage dans le salon des commandes. Pour le pilotage des salons, autorise leur gestion aux endroits voulus. Place le rôle du bot au-dessus des rôles récompenses.
4. Configure les modules pour le serveur sélectionné. Les salons sont désactivés à la première installation. Le bot enregistre les commandes slash pour chaque serveur.

## Personnaliser un serveur

Le ZIP contient le programme, sa page de réglages et les illustrations. Extrais-le dans un dossier, puis ouvre DEMARRER.cmd. Utilise le sélecteur de serveur en haut de la page après installation sur Discord. Le token Discord identifie le bot pour tous ses serveurs. Image Gen accepte une clé OpenAI commune ou une clé propre au serveur. Bienvenue, XP et Twitch fonctionnent sans clé OpenAI.

Le **Centre de commande** affiche la connexion du bot, les compteurs du serveur, le budget Image Gen utilisé et les paliers XP. Clique sur une touche pour ouvrir son module. Le logo Pandora ramène à cette vue. Chaque module se règle pour le serveur sélectionné. Dans **Bienvenue**, active séparément bienvenue et anniversaires, choisis les scènes, leur rotation et la position de l’avatar. Dans **XP et rôles**, coche les salons de gains et de commandes, puis associe chaque palier à son rôle et à son illustration. Dans **Commandes**, les cinq commandes initiales et les commandes ajoutées peuvent être renommées, retirées et limitées à certains salons, rôles ou membres. Le mode « Réglage du module » conserve les restrictions de salon XP et Image Gen. Chaque action de modération vérifie également les permissions Discord de son auteur.

Dans **Twitch**, connecte la chaîne, sélectionne les salons et les rôles puis compose le message. Classe les affiches par ordre de priorité et combine jour, date et catégorie. Pour la fin du direct, choisis le texte, la rediffusion, la superposition et le mode de publication. Les imports d’image prennent effet immédiatement. Enregistre les réglages pour appliquer tes sélections et placements. **Administration** regroupe les actions sur les salons, messages, forums et membres.

## Modules

**Bienvenue** compose une carte PNG en mémoire à partir du fond, de la couleur, de l’avatar et du nom du membre. Le texte accepte `{membre}` et `{serveur}`. Le bouton de salut compte chaque membre une fois.

**XP et rôles** règle les gains par salon, le bonus de création de post, le délai anti-spam commun au serveur, les paliers et le cumul des rôles. Le salon des commandes attribue de l’XP aux messages ordinaires uniquement si un gain y est explicitement configuré. Les commandes sont `/xp`, `/profil [membre]` et `/xp-regles`. Les règles publiées peuvent être épinglées par le bot. Une correction manuelle demande un motif.

**Image Gen** traite les mentions explicites dans le salon configuré. Les droits peuvent porter sur tout le salon, des rôles ou des membres. Les budgets sont cumulatifs par serveur, avec des plafonds individuels facultatifs. L’assistant Terra est activable dans Accès et budget. Il reçoit la mention, du contexte du fil et jusqu’à quatre références Discord en basse définition ; aucun outil ne lui est exposé. Il prépare une création, une retouche ou une réponse. Le programme Rust valide la décision et appelle GPT Image 2.6 Sunburst lorsque nécessaire. Format carré, paysage ou portrait, qualité moyenne. Le compte réserve séparément 0,10 USD pour Terra puis 0,50 USD pour Sunburst plus 0,25 USD par référence sélectionnée. Ces provisions sont remplacées par le coût estimé selon les tokens effectivement retournés. Les projets doivent autoriser les modèles et les routes Responses, images/generations et images/edits. [Modèle image](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst)

L’historique conserve l’auteur, le prompt, le coût estimé et la référence du message. Les images générées transitent en mémoire jusqu’à Discord. Les aperçus de la galerie sont demandés à Discord à l’ouverture. Un message supprimé perd son aperçu.

## Données et connecteur

Le programme écoute sur `http://127.0.0.1:47931`. Il conserve ses réglages et secrets dans le profil du compte Windows, sous `%LOCALAPPDATA%\PandoraDiscord`. Ce dossier est privé et doit être exclu des distributions. La variable `PANDORA_DISCORD_HOME` permet de choisir un autre dossier, à définir aussi pour New Pandora. Le secret d’appairage est créé au premier démarrage. Le connecteur Pandora le lit côté serveur. L’accès Discord public se limite aux fonctions prévues du bot.

Dans Pandora, demande par exemple « Quels sont les forums de mon serveur ? », « Publie le défi dans expérience » ou « Qui a le plus généré sur les sept derniers jours ? ». L’outil `pandora_discord` expose la découverte des serveurs et salons, les réglages, les statistiques, les corrections XP et les opérations sur les salons, forums et messages du bot.

## Compilation

Depuis le projet, exécuter `cargo test --release --locked` puis `cargo build --release --locked` avec Rust et un compilateur C pour SQLite. Copier le binaire de `target/release` à côté de DEMARRER.cmd. La version Windows fournie a été compilée avec la chaîne GNU x86_64.
### Modération et sondages

Dans **Administration → Modération par mots-clés**, active le filtre et ajoute les mots ou les phrases à surveiller. Choisis le salon staff des alertes et personnalise le message privé. La commande /infractions membre, utilisable dans ce salon, affiche le compteur actif et le total conservé. Le total disparaît après un départ de plus de 14 jours. Le compteur actif est partagé entre les expressions d’un même serveur pour chaque membre. Il repart à zéro au seuil ou après la période d’inactivité choisie. Un seuil de 1 applique immédiatement la sanction. Une exclusion temporaire empêche de participer pendant la durée choisie. Une expulsion retire le membre du serveur. Le bot doit pouvoir lire le contenu des messages et disposer des permissions nécessaires dans les salons concernés.

Dans **Commandes**, associe une commande à **Créer un sondage**. Sépare les choix par une barre verticale. Pandora accepte aussi une demande orale précisant le salon, la question et les choix. Le bot doit avoir la permission d’envoyer des sondages.

## Sauvegarde et versions Windows

Dans **Connexion → Sauvegarde locale**, télécharge une copie chiffrée de la base SQLite. Elle contient les clés, les réglages par serveur, les données des membres, les commandes, les historiques et les images importées. Le fichier se restaure avec son mot de passe, y compris sur un autre PC. Les identifiants de salons et de rôles désignent le serveur Discord d’origine. La restauration remplace les données locales au redémarrage et laisse une copie chiffrée `avant-restauration-*.baguette` dans le dossier de données, protégée par le mot de passe saisi pour la restauration.

Pour assembler la distribution, compiler avec `cargo build --release --locked` puis lancer `release/pack-windows.ps1`. Le dossier `dist` contient le ZIP de lancement, l’exécutable de mise à jour et ses empreintes SHA-256. Le script assemble exclusivement les fichiers publics qu’il énumère.

La vérification de mise à jour utilise GitHub Releases au démarrage puis toutes les 24 heures. Le dépôt est fixé à la compilation par `BAGUETTE_UPDATE_REPOSITORY` (par défaut `PandaCoustik/Baguette`). Un tag stable correspondant à la version Cargo prépare la release en brouillon. Une fois la release publiée, Baguette affiche la mise à jour et vérifie l’empreinte de l’exécutable annoncée par GitHub au téléchargement. L’installation est lancée depuis l’interface et garde le dossier de données. Le programme de relève prend une copie SQLite locale avant de lancer une nouvelle version pour pouvoir revenir en arrière en cas d’échec au démarrage.