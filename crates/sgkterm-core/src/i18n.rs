// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Texts of the user interface, in English, French and Spanish.
//!
//! A text lacking a translation does not compile.

use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::{
    discovery::DirectoryError,
    group_run::Status,
    import::{Ignored, ImportError, ImportPlan, Reason, Refusal},
    inventory::{
        AlertColour, AlertLabel, Catalog, Changes, Criterion, FolderId, Inventory, LoadError,
        MethodGroup, OrganisationError,
    },
    kerberos::LoginError,
    kerberos_config::Problem,
    key_files::KeyError,
    origin::Origin,
    password_prompt::Asker,
    session::{Progress, SessionEnd},
    sftp::{FetchError, FilesError, FolderError, Kind, RemoveError, UploadError},
    shortcuts::{Refusal as ShortcutRefusal, System},
    snippets::SnippetError,
    ssh::{
        Delegation, Forward, KerberosFailure, KeyPlace, KeySource, Method, RouteError,
        SettingOrigin, SshError, Step, ordered_groups, printable,
    },
    summary::{Summary, Used},
    themes::ThemeError,
    ticket::TicketStatus,
    transfers::{Choice, TransferError},
    tunnels::{Activity, State, Tunnel, TunnelError},
    vault::{SecretId, VaultError},
    workspaces::NameError,
};

/// A language of the user interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub enum Language {
    /// English.
    #[default]
    #[serde(rename = "en")]
    English,
    /// French.
    #[serde(rename = "fr")]
    French,
    /// Spanish.
    #[serde(rename = "es")]
    Spanish,
}

macro_rules! texts {
    ($($(#[$doc:meta])* $name:ident => ($english:literal, $french:literal, $spanish:literal),)*) => {
        /// A fixed text of the user interface.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Text {
            $($(#[$doc])* $name,)*
        }

        impl Text {
            /// Every text.
            pub const ALL: &'static [Text] = &[$(Text::$name,)*];
        }

        impl Language {
            /// The text in this language.
            pub fn text(self, text: Text) -> &'static str {
                match text {
                    $(Text::$name => self.choose($english, $french, $spanish),)*
                }
            }

            /// A text naming keys, as the system calls them: the Command key of a
            /// Mac is Control elsewhere.
            pub fn keyed(self, text: Text, system: System) -> String {
                let written = self.text(text);
                match system {
                    System::Mac => written.to_owned(),
                    System::Linux => written.replace("⌘ ", "Ctrl+").replace('⌘', "Ctrl+"),
                }
            }
        }
    };
}

texts! {
    /// Menu entry sharing a pane.
    ShareWithAgent => ("Share with an agent", "Partager avec un agent", "Compartir con un agente"),
    /// Menu entry ending the share of a pane.
    StopSharingWithAgent => ("Stop sharing with the agent", "Ne plus partager avec l’agent", "Dejar de compartir con el agente"),
    /// Menu entry sharing every pane of the tab.
    ShareTabWithAgent => ("Share the whole tab with an agent", "Partager tout l’onglet avec un agent", "Compartir toda la pestaña con un agente"),
    /// Menu entry ending the share of the tab.
    StopSharingTab => ("Stop sharing the whole tab", "Ne plus partager tout l’onglet", "Dejar de compartir toda la pestaña"),
    /// Menu entry handing over the selection.
    SelectionToAgent => ("Give the selection to the agent", "Donner la sélection à l’agent", "Dar la selección al agente"),
    /// Said once the agent has a text.
    GivenToAgent => ("The agent can now read it.", "L’agent peut maintenant le lire.", "El agente ya puede leerlo."),
    /// Button handing a diagnosis to the agent.
    DiagnosisToAgent => ("Give to the agent", "Donner à l’agent", "Dar al agente"),
    /// Body of the notification of a request made while SGKterm is not in front.
    AgentWaits => ("An agent is waiting for your answer.", "Un agent attend votre réponse.", "Un agente espera tu respuesta."),
    /// On the mark of a shared pane, to let commands run without a click.
    RunUnasked => ("Ask only for risky commands…", "Ne demander que pour les commandes sensibles…", "Preguntar solo por órdenes sensibles…"),
    /// Title of the question before.
    RunUnaskedTitle => ("Ask you only for risky commands?", "Ne vous demander que pour les commandes sensibles ?", "¿Preguntarle solo por las órdenes sensibles?"),
    /// What may happen.
    RunUnaskedHarm => ("It can then change or break these machines without you seeing it coming, also if a text it read misled it.", "Il peut alors modifier ou casser ces machines sans que vous le voyiez venir, y compris trompé par un texte qu’il a lu.", "Puede entonces modificar o dañar estas máquinas sin que usted lo vea venir, también si un texto leído lo engaña."),
    /// What still takes a click.
    RunUnaskedStill => ("Still asked: sudo, commands known to destroy or write a file, files and servers to open. That list is not complete.", "Toujours demandés : sudo, les commandes reconnues comme destructrices ou écrivant un fichier, les fichiers et les serveurs à ouvrir. Cette liste n’est pas complète.", "Se siguen preguntando: sudo, las órdenes reconocidas como destructivas o que escriben un archivo, los archivos y los servidores por abrir. La lista no es completa."),
    /// Name of the settings category.
    CategoryAgents => ("Agents", "Agents", "Agentes"),
    /// Title of the question before agents are allowed.
    AllowAgentsTitle => ("Let an AI agent work with your terminals?", "Laisser un agent d’IA travailler avec vos terminaux ?", "¿Dejar que un agente de IA trabaje con sus terminales?"),
    /// What an agent reads.
    AllowAgentsReads => ("It reads only the panes you share, one by one or a whole tab.", "Il ne lit que les panneaux que vous partagez, un par un ou tout un onglet.", "Solo lee los paneles que usted comparte, uno a uno o toda una pestaña."),
    /// What an agent cannot do alone.
    AllowAgentsActs => ("It proposes commands; nothing runs until you click, unless you say so for a tab.", "Il propose des commandes ; rien ne s’exécute sans votre clic, sauf si vous le décidez pour un onglet.", "Propone órdenes; nada se ejecuta sin su clic, salvo si usted lo decide para una pestaña."),
    /// Where what it reads goes.
    AllowAgentsProvider => ("What it reads is sent to the provider of its model. Known secrets are masked, without any guarantee.", "Ce qu’il lit est envoyé au fournisseur de son modèle. Les secrets reconnus sont masqués, sans garantie.", "Lo que lee se envía al proveedor de su modelo. Los secretos reconocidos se ocultan, sin garantía."),
    /// Button allowing agents.
    AllowAgents => ("Allow", "Autoriser", "Permitir"),
    /// Setting turning agent access on.
    AgentsAllowed => ("Allow agent access", "Autoriser l’accès des agents", "Permitir el acceso de agentes"),
    /// Button ending every share.
    StopAllSharing => ("Stop all sharing", "Arrêter tous les partages", "Dejar de compartir todo"),
    /// Heading of the folders and tags never shared.
    NeverShared => ("Never shareable: click a folder or a tag", "Jamais partageable : cliquez un dossier ou une étiquette", "Nunca compartible: pulse una carpeta o una etiqueta"),
    /// Said when the inventory has neither folder nor tag.
    NothingToForbid => ("The inventory has no folder nor tag yet.", "L’inventaire n’a encore ni dossier ni étiquette.", "El inventario aún no tiene carpetas ni etiquetas."),
    /// Said when a pane may not be shared.
    NeverShareable => ("This server is never shareable: see Settings, Agents.", "Ce serveur n’est jamais partageable : voir Réglages, Agents.", "Este servidor nunca se puede compartir: vea Ajustes, Agentes."),
    /// Heading of the agents found on the computer.
    AgentConnect => ("Connect your agent", "Connecter votre agent", "Conectar su agente"),
    /// Button writing the configuration.
    AgentAdd => ("Connect", "Connecter", "Conectar"),
    /// State of an agent configured.
    AgentConnected => ("connected", "connecté", "conectado"),
    /// State of an agent not installed.
    AgentNotFound => ("not found on this computer", "introuvable sur cet ordinateur", "no encontrado en este equipo"),
    /// State of an agent whose entry is stale.
    AgentOutdated => ("to connect again", "à reconnecter", "volver a conectar"),
    /// State of an agent whose file cannot be read.
    AgentUnreadable => ("its file cannot be read: copy the block by hand", "son fichier est illisible : copiez le bloc à la main", "su archivo no se puede leer: copie el bloque a mano"),
    /// Button removing SGKterm from an agent.
    AgentRemove => ("Remove", "Retirer", "Quitar"),
    /// Button copying the configuration block.
    CopyBlock => ("Copy the block", "Copier le bloc", "Copiar el bloque"),
    /// Said after an agent is connected.
    AgentRestart => ("Restart the agent for it to see SGKterm.", "Redémarrez l’agent pour qu’il voie SGKterm.", "Reinicie el agente para que vea SGKterm."),
    /// Said when the configuration could not be written.
    AgentWriteFailed => ("The file was not changed.", "Le fichier n’a pas été modifié.", "El archivo no se ha modificado."),
    /// Button saving the report of what agents asked.
    SaveReport => ("Save a report…", "Enregistrer un compte rendu…", "Guardar un informe…"),
    /// Button refusing.
    RefuseRequest => ("Refuse", "Refuser", "Rechazar"),
    /// Button putting a command at the prompt.
    Insert => ("Insert", "Insérer", "Insertar"),
    /// Button running a command.
    Execute => ("Execute", "Exécuter", "Ejecutar"),
    /// Stops what runs where an agent asks.
    SendInterrupt => ("Stop it (Ctrl+C)", "L’arrêter (Ctrl+C)", "Detenerlo (Ctrl+C)"),
    /// What an agent asks before the reason it gives.
    AgentAsksInterrupt => ("The agent asks to stop what runs.", "L’agent demande à arrêter ce qui tourne.", "El agente pide detener lo que se ejecuta."),
    /// Second click for a command that destroys.
    ConfirmExecute => ("Confirm execution", "Confirmer l’exécution", "Confirmar la ejecución"),
    /// Button copying a command.
    CopyProposed => ("Copy", "Copier", "Copiar"),
    /// Why a command cannot run now.
    PromptNotReady => ("Waiting for an empty prompt.", "En attente d’une invite vide.", "Esperando un prompt vacío."),
    /// What makes a command of an agent runnable on a server not followed.
    ProposalFollow => ("To run it from here, tick “Follow the commands of servers” in Settings, Terminal, then open the server again.", "Pour l’exécuter d’ici, cochez « Suivre les commandes des serveurs » dans Réglages, Terminal, puis rouvrez le serveur.", "Para ejecutarla desde aquí, marque «Seguir los comandos de los servidores» en Ajustes, Terminal, y vuelva a abrir el servidor."),
    /// Why only copying is offered.
    ProposalUnfollowed => ("Commands are not followed here: copy it.", "Les commandes ne sont pas suivies ici : copiez-la.", "Aquí no se siguen las órdenes: cópiela."),
    /// Why a long command cannot be run at once.
    ProposalLong => ("Long command: insert it and read it before running it.", "Commande longue : insérez-la et relisez-la avant de l’exécuter.", "Orden larga: insértela y revísela antes de ejecutarla."),
    /// Warning of a command removing files.
    RiskDeletes => ("Warning: this removes files.", "Attention : supprime des fichiers.", "Atención: borra archivos."),
    /// Warning of a command writing over a disk.
    RiskDisk => ("Warning: this writes over a disk.", "Attention : écrit sur un disque.", "Atención: escribe en un disco."),
    /// Warning of a command stopping something.
    RiskStops => ("Warning: this stops the machine, a service or a process.", "Attention : arrête la machine, un service ou un processus.", "Atención: detiene la máquina, un servicio o un proceso."),
    /// Warning of a command running a download.
    RiskRunsDownload => ("Warning: this runs what it downloads.", "Attention : exécute ce qu’elle télécharge.", "Atención: ejecuta lo que descarga."),
    /// Warning of a command changing many rights.
    RiskRights => ("Warning: this changes the rights of many files.", "Attention : change les droits de nombreux fichiers.", "Atención: cambia los permisos de muchos archivos."),
    /// Warning of a command removing data.
    RiskData => ("Warning: this removes data.", "Attention : supprime des données.", "Atención: borra datos."),
    /// Warning of a command changing the network.
    RiskNetwork => ("Warning: this changes what the network lets through.", "Attention : modifie ce que le réseau laisse passer.", "Atención: cambia lo que la red deja pasar."),
    /// Button letting a file be read.
    LetRead => ("Let it read", "Laisser lire", "Dejar leer"),
    /// Button showing the difference of a file.
    ShowDifference => ("Show the difference", "Voir la différence", "Ver la diferencia"),
    /// Button writing a file.
    WriteFile => ("Write the file", "Écrire le fichier", "Escribir el archivo"),
    /// While a file is fetched.
    Fetching => ("Reading the file…", "Lecture du fichier…", "Leyendo el archivo…"),
    /// When a file cannot be given.
    FileUnavailable => ("The file cannot be read, or is too large.", "Le fichier est illisible, ou trop gros.", "El archivo no se puede leer o es demasiado grande."),
    /// When a file could not be written.
    FileNotWritten => ("The file was not written. A command with sudo is proposed.", "Le fichier n’a pas été écrit. Une commande avec sudo est proposée.", "El archivo no se ha escrito. Se propone una orden con sudo."),
    /// When the sharing is shown on a pane without command tracking.
    WithoutTracking => ("without command tracking", "sans suivi des commandes", "sin seguimiento de órdenes"),
    /// Ends what commands of agents run without a click.
    AskEachTime => ("Ask each time again", "Redemander à chaque fois", "Volver a preguntar siempre"),
    /// Button ending a share.
    StopSharing => ("Stop sharing", "Ne plus partager", "Dejar de compartir"),
    /// Button opening a server asked for.
    OpenAndShare => ("Open and share", "Ouvrir et partager", "Abrir y compartir"),
    /// Menu holding the commands about the application.
    ApplicationMenu => ("SGKterm", "SGKterm", "SGKterm"),
    /// Names the button that opens the menu.
    MenuButton => ("Menu", "Menu", "Menú"),
    /// Menu holding the commands about tabs.
    TabMenu => ("Tab", "Onglet", "Pestaña"),
    /// Menu holding the commands about the clipboard.
    EditMenu => ("Edit", "Édition", "Edición"),
    /// Opens a tab.
    NewTab => ("New tab", "Nouvel onglet", "Nueva pestaña"),
    /// Closes the active tab.
    CloseTab => ("Close tab", "Fermer l’onglet", "Cerrar pestaña"),
    /// Divides the pane in two, side by side.
    SplitColumns => ("Split side by side", "Diviser côte à côte", "Dividir en columnas"),
    /// Divides the pane in two, one above the other.
    SplitRows => ("Split top and bottom", "Diviser en haut et en bas", "Dividir arriba y abajo"),
    /// Command giving a pane a tab of its own.
    PaneToTab => ("Move pane to new tab", "Déplacer le panneau vers un nouvel onglet", "Mover el panel a una pestaña nueva"),
    /// Closes the focused pane.
    ClosePane => ("Close pane", "Fermer le panneau", "Cerrar el panel"),
    /// Gives the keyboard to the pane on the left.
    PaneLeft => ("Pane on the left", "Panneau de gauche", "Panel de la izquierda"),
    /// Gives the keyboard to the pane on the right.
    PaneRight => ("Pane on the right", "Panneau de droite", "Panel de la derecha"),
    /// Gives the keyboard to the pane above.
    PaneUp => ("Pane above", "Panneau du dessus", "Panel de arriba"),
    /// Gives the keyboard to the pane below.
    PaneDown => ("Pane below", "Panneau du dessous", "Panel de abajo"),
    /// Opens a server beside the current terminal.
    OpenBeside => ("Open beside", "Ouvrir à côté", "Abrir al lado"),
    /// Asks before closing a tab.
    CloseTabTitle => ("Close this tab?", "Fermer cet onglet ?", "¿Cerrar esta pestaña?"),
    /// No pane can be added for want of room.
    NoRoomForPane => (
        "There is not enough room for another pane.",
        "Il n’y a pas assez de place pour un panneau de plus.",
        "No hay sitio para otro panel."
    ),
    /// The menu entry opening the list of shortcuts.
    ShortcutsMenu => ("Shortcuts…", "Raccourcis…", "Atajos…"),
    /// Title of that list.
    ShortcutsTitle => ("Shortcuts", "Raccourcis", "Atajos"),
    /// Said of a command without a shortcut.
    NoShortcut => ("none", "aucun", "ninguno"),
    /// Said of a command whose shortcut the user chose.
    ShortcutChanged => ("changed", "modifié", "modificado"),
    /// Asks for a new shortcut.
    ChangeShortcut => ("Change…", "Modifier…", "Cambiar…"),
    /// Leaves a command without a shortcut.
    RemoveShortcut => ("Remove", "Retirer", "Quitar"),
    /// Gives a command its shortcut of origin.
    DefaultShortcut => ("Default", "Par défaut", "Predeterminado"),
    /// Gives every command its shortcut of origin.
    DefaultShortcuts => ("Restore all", "Tout rétablir", "Restablecer todo"),
    /// What of the keys cannot be changed.
    ShortcutsHint => (
        "Showing a tab by its rank and the keys of the lists cannot be changed.",
        "L’affichage d’un onglet par son rang et les touches des listes ne se modifient pas.",
        "Mostrar una pestaña por su número y las teclas de las listas no se pueden cambiar."
    ),
    /// A pane was to receive something but was closed meanwhile.
    PaneGone => (
        "That pane was closed meanwhile.",
        "Ce panneau a été fermé entre-temps.",
        "Ese panel se cerró entretanto."
    ),
    /// The question of a pane opened by a division.
    PaneChooserTitle => (
        "What goes in this pane?",
        "Que mettre dans ce panneau ?",
        "¿Qué poner en este panel?"
    ),
    /// What else may be done with it.
    PaneChooserHint => (
        "Or drag a tab here. Escape closes the pane.",
        "Ou glissez un onglet ici. Échap ferme le panneau.",
        "O arrastre una pestaña aquí. Esc cierra el panel."
    ),
    /// The choice of a terminal of this computer.
    LocalChoice => ("Local terminal", "Terminal local", "Terminal local"),
    /// The name of a tab holding only a pane still to be filled.
    NewPane => ("New pane", "Nouveau panneau", "Panel nuevo"),
    /// A tab holds as many panes as it may.
    TooManyPanes => (
        "A tab holds 16 panes at most.",
        "Un onglet contient 16 panneaux au plus.",
        "Una pestaña tiene 16 paneles como máximo."
    ),
    /// A session waits for its turn to open.
    WaitingToConnect => (
        "Waiting for its turn to connect…",
        "En attente de son tour pour se connecter…",
        "Esperando su turno para conectar…"
    ),
    /// Activates the following tab.
    NextTab => ("Next tab", "Onglet suivant", "Pestaña siguiente"),
    /// Activates the preceding tab.
    PreviousTab => ("Previous tab", "Onglet précédent", "Pestaña anterior"),
    /// Copies the selection.
    Copy => ("Copy", "Copier", "Copiar"),
    /// Pastes the clipboard.
    Paste => ("Paste", "Coller", "Pegar"),
    /// Leaves the application.
    Quit => ("Quit SGKterm", "Quitter SGKterm", "Salir de SGKterm"),
    /// Says what the application is.
    AboutMenu => ("About SGKterm", "À propos de SGKterm", "Acerca de SGKterm"),
    /// Hides the application.
    HideMenu => ("Hide SGKterm", "Masquer SGKterm", "Ocultar SGKterm"),
    /// Hides the other applications.
    HideOthersMenu => ("Hide others", "Masquer les autres", "Ocultar otros"),
    /// Shows every application again.
    ShowAllMenu => ("Show all", "Tout afficher", "Mostrar todo"),
    /// Puts the window away.
    MinimizeMenu => ("Minimize", "Placer dans le Dock", "Minimizar"),
    /// Enlarges the window, or gives it back its size.
    ZoomMenu => ("Zoom", "Réduire/agrandir", "Zoom"),
    /// Closes the window.
    CloseWindow => ("Close window", "Fermer la fenêtre", "Cerrar la ventana"),
    /// Fills the screen with the window, or gives it back its place.
    FullScreen => ("Full screen", "Plein écran", "Pantalla completa"),
    /// Puts the window away, as a Linux desktop says it.
    MinimizeWindow => ("Minimize", "Réduire", "Minimizar"),
    /// Makes the window fill the screen.
    MaximizeWindow => ("Maximize", "Agrandir", "Maximizar"),
    /// Gives a window back the size it had.
    RestoreWindow => ("Restore", "Restaurer", "Restaurar"),
    /// Enlarges or restores the window, as a Linux desktop says it.
    MaximizeOrRestore => ("Maximize or restore", "Agrandir ou restaurer", "Maximizar o restaurar"),
    /// Menu of the window.
    WindowMenu => ("Window", "Fenêtre", "Ventana"),
    /// The services macOS offers every application.
    ServicesMenu => ("Services", "Services", "Servicios"),
    /// Command opening the session of a pane again, once it ended.
    Reconnect => ("Reconnect", "Reconnecter", "Reconectar"),
    /// Said under a session that ended, which a key then opens again.
    PressToReconnect => (
        "Press any key to reconnect, or right-click, then “Reconnect”.",
        "Appuyez sur une touche pour vous reconnecter, ou clic droit, puis « Reconnecter ».",
        "Pulse una tecla para volver a conectarse, o clic derecho y «Reconectar»."
    ),
    /// Said when a session ended is being opened again.
    Reconnecting => ("Reconnecting…", "Reconnexion…", "Reconectando…"),
    /// Command following the connection of a pane step by step.
    Diagnose => ("Diagnose connection…", "Diagnostiquer la connexion…", "Diagnosticar la conexión…"),
    /// The button diagnosing the server chosen.
    DiagnoseButton => ("Diagnose", "Diagnostiquer", "Diagnosticar"),
    /// Title of the screen of a diagnosis.
    DiagnosisHeading => ("Diagnosis", "Diagnostic", "Diagnóstico"),
    /// Says that steps may still come.
    DiagnosisRunning => ("In progress…", "En cours…", "En curso…"),
    /// Copies the report that hides whom it is about.
    CopyReport => ("Copy report", "Copier le rapport", "Copiar el informe"),
    /// Copies everything the diagnosis says.
    CopyFullReport => ("Copy complete report", "Copier le rapport complet", "Copiar el informe completo"),
    /// Where a setting comes from: what the user wrote to connect.
    TypedOrigin => ("typed", "saisi", "escrito"),
    /// Looks for a new version.
    CheckForUpdates => (
        "Check for Updates…",
        "Rechercher une mise à jour…",
        "Buscar actualizaciones…"
    ),
    /// Turns the search for new versions on and off.
    AutomaticUpdates => (
        "Check for Updates Automatically",
        "Rechercher les mises à jour automatiquement",
        "Buscar actualizaciones automáticamente"
    ),
    /// Said when a look asked for finds nothing newer.
    UpToDate => (
        "SGKterm is up to date.",
        "SGKterm est à jour.",
        "SGKterm está actualizado."
    ),
    /// Said when a look asked for could not ask.
    UpdateUnchecked => (
        "Could not check for updates: the server of the packages was not reached.",
        "Impossible de vérifier les mises à jour : le serveur des paquets n’a pas répondu.",
        "No se ha podido buscar actualizaciones: el servidor de paquetes no ha respondido."
    ),
    /// Says that a downloaded version waits for the application to be quit.
    UpdateWaits => (
        "The update is ready. It installs when you quit SGKterm: your sessions go on until then.",
        "La mise à jour est prête. Elle s’installera quand vous quitterez SGKterm : vos sessions continuent d’ici là.",
        "La actualización está lista. Se instalará al salir de SGKterm: sus sesiones siguen hasta entonces."
    ),
    /// Command opening the search of everything.
    PaletteMenu => ("Command palette…", "Palette de commandes…", "Paleta de comandos…"),
    /// What the empty field of the palette asks for.
    PaletteSearch => (
        "Search commands, servers, workspaces, snippets…",
        "Chercher commandes, serveurs, espaces, snippets…",
        "Buscar comandos, servidores, espacios, fragmentos…"
    ),
    /// Says that no line answers the search.
    PaletteNothing => ("Nothing found.", "Rien ne correspond.", "No se encontró nada."),
    /// The kind of a line of the palette: a command.
    PaletteCommand => ("Command", "Commande", "Comando"),
    /// The kind of a line of the palette: a server.
    PaletteServer => ("Server", "Serveur", "Servidor"),
    /// The kind of a line of the palette: a workspace.
    PaletteWorkspace => ("Workspace", "Espace de travail", "Espacio de trabajo"),
    /// The kind of a line of the palette: a snippet.
    PaletteSnippet => ("Snippet", "Snippet", "Fragmento"),
    /// The kind of a line of the palette: a tunnel.
    PaletteTunnel => ("Tunnel", "Tunnel", "Túnel"),
    /// The kind of a line of the palette: a theme.
    PaletteTheme => ("Theme", "Thème", "Tema"),
    /// Said under a connection that failed.
    DiagnosisOffered => (
        "To follow it step by step: right-click, then “Diagnose connection…”.",
        "Pour la suivre pas à pas : clic droit, puis « Diagnostiquer la connexion… ».",
        "Para seguirla paso a paso: clic derecho y «Diagnosticar la conexión…»."
    ),
    /// What the copied report hides.
    ReportExplained => (
        "No shell is opened and no saved password is sent. The report hides names, addresses, accounts and keys; the complete one hides nothing of them.",
        "Aucun shell n’est ouvert et aucun mot de passe gardé n’est envoyé. Le rapport masque noms, adresses, comptes et clés ; le rapport complet n’en masque rien.",
        "No se abre ningún shell ni se envía ninguna contraseña guardada. El informe oculta nombres, direcciones, cuentas y claves; el completo no oculta nada de eso."
    ),
    /// Says that a report is in the clipboard.
    ReportCopied => ("Copied.", "Copié.", "Copiado."),
    /// Runs a diagnosis anew.
    RunAgain => ("Run again", "Relancer", "Repetir"),
    /// Shows the log of the application.
    ShowLogs => ("Show logs", "Afficher les journaux", "Mostrar los registros"),
    /// Shows the licences of what the application carries.
    Licences => ("Licences", "Licences", "Licencias"),
    /// Explains a build made to be tried.
    TrialExplained => (
        "A build for trying changes: it keeps its files in its own folder, apart from those of SGKterm.",
        "Une version construite pour essayer des changements : elle garde ses fichiers dans son propre dossier, à part de ceux de SGKterm.",
        "Una versión creada para probar cambios: guarda sus archivos en su propia carpeta, aparte de los de SGKterm."
    ),
    /// Copies the files of another version into those of this one.
    CopyDataMenu => ("Copy files from another version…", "Copier les fichiers d’une autre version…", "Copiar los archivos de otra versión…"),
    /// Copies the files.
    CopyThem => ("Copy them", "Les copier", "Copiarlos"),
    /// Starts without the files.
    StartEmpty => ("Start empty", "Partir à vide", "Empezar vacío"),
    /// Title of a tab running a shell of this computer.
    LocalTerminal => ("Terminal", "Terminal", "Terminal"),
    /// Opens the dialog of a connection.
    QuickConnect => ("Quick connect…", "Connexion rapide…", "Conexión rápida…"),
    /// Title of that dialog.
    QuickConnectTitle => ("Quick connect", "Connexion rapide", "Conexión rápida"),
    /// The destination.
    ServerField => (
        "Server (account@address:port)",
        "Serveur (compte@adresse:port)",
        "Servidor (cuenta@dirección:puerto)"
    ),
    /// The jump hosts.
    JumpHostsField => (
        "Go through these servers first (jump hosts), separated by commas (optional)",
        "Passer d’abord par ces serveurs (rebond), séparés par des virgules (facultatif)",
        "Pasar antes por estos servidores (salto), separados por comas (opcional)"
    ),
    /// A private key.
    KeyFileField => (
        "Private key file (optional)",
        "Fichier de clé privée (facultatif)",
        "Archivo de clave privada (opcional)"
    ),
    /// Opens the connection.
    Connect => ("Connect", "Se connecter", "Conectar"),
    /// Gives up.
    Cancel => ("Cancel", "Annuler", "Cancelar"),
    /// Goes on.
    Continue => ("Continue", "Continuer", "Continuar"),
    /// Does without a secret.
    Skip => ("Skip", "Passer", "Omitir"),
    /// Trusts a server key.
    Trust => ("Trust this key", "Faire confiance", "Confiar en esta clave"),
    /// Refuses a server key.
    Refuse => ("Refuse", "Refuser", "Rechazar"),
    /// Title of the question about an unknown server.
    HostKeyTitle => ("Unknown server", "Serveur inconnu", "Servidor desconocido"),
    /// What that question means.
    HostKeyExplanation => (
        "Check this fingerprint with the administrator of the server before trusting it.",
        "Vérifiez cette empreinte auprès de l’administrateur du serveur avant de lui faire confiance.",
        "Compruebe esta huella con el administrador del servidor antes de confiar en él."
    ),
    /// Title of the question about a server whose key changed.
    HostKeyChangedTitle => ("The server key changed", "La clé du serveur a changé", "La clave del servidor ha cambiado"),
    /// What that question means.
    HostKeyChangedExplanation => (
        "The server presents another key than the one recorded. It may have been reinstalled, or someone may be intercepting the connection. Replace the key only once its administrator confirms the new fingerprint.",
        "Le serveur présente une autre clé que celle enregistrée. Il a pu être réinstallé, ou quelqu’un intercepte la connexion. Ne remplacez la clé qu’après confirmation de la nouvelle empreinte par son administrateur.",
        "El servidor presenta una clave distinta de la registrada. Puede que se haya reinstalado, o que alguien esté interceptando la conexión. Sustituya la clave solo cuando su administrador confirme la nueva huella."
    ),
    /// Accepts the new key of a server in place of the recorded one.
    ReplaceKey => ("Replace the key", "Remplacer la clé", "Sustituir la clave"),
    /// Names a fingerprint recorded before.
    RecordedKeyLabel => ("Recorded fingerprint", "Empreinte enregistrée", "Huella registrada"),
    /// Names where a key is recorded.
    RecordedInLabel => ("Recorded in", "Enregistrée dans", "Registrada en"),
    /// Names the fingerprint now presented.
    NewKeyLabel => ("New fingerprint", "Nouvelle empreinte", "Nueva huella"),
    /// Names the server of a key.
    ServerLabel => ("Server", "Serveur", "Servidor"),
    /// Names the algorithm of a key.
    AlgorithmLabel => ("Algorithm", "Algorithme", "Algoritmo"),
    /// Names the fingerprint of a key.
    FingerprintLabel => ("Fingerprint", "Empreinte", "Huella"),
    /// Title of a password question.
    PasswordTitle => ("Password", "Mot de passe", "Contraseña"),
    /// The password.
    PasswordField => ("Password", "Mot de passe", "Contraseña"),
    /// What a password kept for an account name serves.
    SudoKind => (
        "sudo passwords",
        "Mots de passe sudo",
        "Contraseñas de sudo"
    ),
    /// A password of sudo that has no scope of its own.
    SudoDefault => (
        "As the folders and servers say",
        "Selon les dossiers et les serveurs",
        "Según las carpetas y los servidores"
    ),
    /// A password of sudo that is offered nowhere.
    SudoNowhere => ("Not offered", "Non proposé", "No se ofrece"),
    /// Writes a password into the vault.
    AddPassword => ("Add a sudo password…", "Ajouter un mot de passe sudo…", "Añadir una contraseña de sudo…"),
    /// Keeps what was typed in that dialog.
    AddButton => ("Add", "Ajouter", "Añadir"),
    /// Title of that dialog.
    AddPasswordTitle => ("Add a sudo password", "Ajouter un mot de passe sudo", "Añadir una contraseña de sudo"),
    /// What the server field decides.
    AddPasswordExplanation => (
        "The password of the account that sudo asks for, when it is not the one used to log in: that one, kept with a server, a folder or an identity, answers sudo already.",
        "Le mot de passe que demande sudo pour ce compte, quand ce n’est pas celui de la connexion : celui-là, gardé avec un serveur, un dossier ou une identité, répond déjà à sudo.",
        "La contraseña que sudo pide para esa cuenta, cuando no es la del acceso: esa, guardada con un servidor, una carpeta o una identidad, ya responde a sudo."
    ),
    /// The account name of a password.
    KeptAccount => ("Account", "Compte", "Cuenta"),
    /// The password, which stays as it is when nothing is typed.
    PasswordFieldOrKeep => (
        "New password (empty keeps it)",
        "Nouveau mot de passe (vide : inchangé)",
        "Nueva contraseña (vacía: sin cambios)"
    ),
    /// Title of the question about a password of sudo that no tag reaches.
    SudoLostTitle => (
        "A sudo password reaches no server",
        "Un mot de passe sudo n’atteint plus aucun serveur",
        "Una contraseña de sudo ya no llega a ningún servidor"
    ),
    /// Stops offering it.
    DisableSudoButton => (
        "Disable sudo for it",
        "Désactiver le sudo",
        "Desactivar sudo"
    ),
    /// Removes it from the vault.
    DeletePasswordButton => (
        "Delete the password",
        "Supprimer le mot de passe",
        "Eliminar la contraseña"
    ),
    /// Where a password of sudo is offered.
    SudoWhere => ("Offered on", "Proposé sur", "Ofrecida en"),
    /// Every server.
    SudoEverywhere => ("Every server", "Tous les serveurs", "Todos los servidores"),
    /// The servers carrying tags.
    SudoWithTags => (
        "Chosen tags and servers",
        "Des tags et des serveurs choisis",
        "Etiquetas y servidores elegidos"
    ),
    /// The label of the tags and servers a password of `sudo` is offered on.
    SudoTargetsLabel => (
        "Tags and servers",
        "Tags et serveurs",
        "Etiquetas y servidores"
    ),
    /// What is said where nothing is typed yet among them.
    SudoTargetsPlaceholder => (
        "A tag, or @ and a server, then Return",
        "Un tag, ou @ et un serveur, puis Entrée",
        "Una etiqueta, o @ y un servidor, y pulse Intro"
    ),
    /// No tag was chosen for a password of sudo.
    SudoTagsWanted => (
        "Choose at least one tag or server.",
        "Choisissez au moins un tag ou un serveur.",
        "Elija al menos una etiqueta o un servidor."
    ),
    /// The password again.
    KeptPasswordAgain => ("Password, again", "Mot de passe, de nouveau", "Contraseña, otra vez"),
    /// Shown at the top of a list of options that is searched, before anything is typed.
    TypeToSearch => ("Type to search", "Saisir pour chercher", "Escriba para buscar"),
    /// Under the password of an identity: it answers sudo too.
    IdentitySudoHint => (
        "This password also answers sudo on the servers that use this identity. For another password for sudo: Vault, Add a sudo password.",
        "Ce mot de passe répond aussi à sudo sur les serveurs qui utilisent cette identité. Pour un autre mot de passe sudo : Coffre, Ajouter un mot de passe sudo.",
        "Esta contraseña también responde a sudo en los servidores que usan esta identidad. Para otra contraseña de sudo: Cofre, Añadir una contraseña de sudo."
    ),
    /// The button of the vault that adds an identity.
    AddIdentityButton => ("Add an identity…", "Ajouter une identité…", "Añadir una identidad…"),
    /// No folder nor server to give an identity to.
    NoPlaceForIdentity => (
        "An identity belongs to a folder or a server: make one first.",
        "Une identité appartient à un dossier ou à un serveur : créez-en d’abord un.",
        "Una identidad pertenece a una carpeta o a un servidor: cree uno antes."
    ),
    /// Writes another value for what the vault keeps.
    ChangeKept => ("Edit…", "Modifier…", "Editar…"),
    /// Title of that dialog.
    ChangeKeptTitle => ("Edit a password", "Modifier un mot de passe", "Editar una contraseña"),
    /// No usable account name was typed.
    AccountNameWanted => (
        "Type an account name, without spaces or @.",
        "Saisissez un nom de compte, sans espace ni @.",
        "Escriba un nombre de cuenta, sin espacios ni @."
    ),
    /// No password was typed.
    PasswordWanted => ("Type the password.", "Saisissez le mot de passe.", "Escriba la contraseña."),
    /// The vault already keeps something there.
    KeptAlready => (
        "The vault already keeps this password: select it in the list to change it.",
        "Le coffre garde déjà ce mot de passe : choisissez-le dans la liste pour le modifier.",
        "El cofre ya guarda esta contraseña: elíjala en la lista para cambiarla."
    ),
    /// Added to the offer of a password while input is synchronized.
    FillEachPane => (
        "Synchronized: each pane gets its own.",
        "Synchro : chaque panneau reçoit le sien.",
        "Sincronizado: cada panel recibe la suya."
    ),
    /// Title of a passphrase question.
    PassphraseTitle => ("Protected key", "Clé protégée", "Clave protegida"),
    /// The passphrase.
    PassphraseField => ("Passphrase", "Phrase secrète", "Frase de contraseña"),
    /// Title of the questions of a server.
    InteractiveTitle => (
        "The server asks",
        "Le serveur demande",
        "El servidor pregunta"
    ),
    /// Without a home folder, accepted keys could not be kept.
    NoHomeFolder => (
        "No home folder: server keys cannot be recorded.",
        "Aucun dossier personnel : les clés des serveurs ne peuvent pas être enregistrées.",
        "No hay carpeta personal: no se pueden registrar las claves de los servidores."
    ),
    /// Menu about what is displayed.
    ViewMenu => ("View", "Présentation", "Visualización"),
    /// Opens the choice of themes.
    Themes => ("Themes…", "Thèmes…", "Temas…"),
    /// Title of that choice.
    ThemesTitle => ("Themes", "Thèmes", "Temas"),
    /// Imports theme files.
    ImportThemes => ("Import…", "Importer…", "Importar…"),
    /// Keeps the chosen themes.
    Apply => ("Apply", "Appliquer", "Aplicar"),
    /// Marks a theme of the user.
    Imported => ("imported", "importé", "importado"),
    /// Marks a theme hard to read.
    LowContrast => ("low contrast", "contraste faible", "contraste bajo"),
    /// Removes an imported theme.
    DeleteTheme => ("Delete", "Supprimer", "Eliminar"),
    /// Confirms that removal.
    ConfirmDelete => ("Confirm deletion", "Confirmer la suppression", "Confirmar eliminación"),
    /// The choice of themes could not be kept.
    ThemesNotSaved => (
        "The choice of themes could not be saved.",
        "Le choix des thèmes n’a pas pu être enregistré.",
        "No se pudo guardar la elección de temas."
    ),
    /// Keeps a secret in the vault.
    RememberSecret => (
        "Remember in the vault",
        "Mémoriser dans le coffre",
        "Recordar en el cofre"
    ),
    /// Opens the vault.
    UnlockVault => ("Unlock the vault…", "Ouvrir le coffre…", "Abrir el cofre…"),
    /// Creates the vault.
    CreateVault => ("Create a vault…", "Créer un coffre…", "Crear un cofre…"),
    /// Title of the creation of the vault.
    CreateVaultTitle => ("Create the vault", "Créer le coffre", "Crear el cofre"),
    /// Title of its opening.
    UnlockVaultTitle => ("Unlock the vault", "Ouvrir le coffre", "Abrir el cofre"),
    /// What the vault is.
    VaultExplanation => (
        "The vault encrypts the passwords you ask SGKterm to remember. A lost master password cannot be recovered.",
        "Le coffre chiffre les mots de passe que vous demandez à SGKterm de mémoriser. Un mot de passe maître perdu est irrécupérable.",
        "El cofre cifra las contraseñas que pida a SGKterm recordar. Una contraseña maestra perdida no se puede recuperar."
    ),
    /// The master password.
    MasterPassword => ("Master password", "Mot de passe maître", "Contraseña maestra"),
    /// The same again.
    ConfirmPassword => (
        "Master password, again",
        "Mot de passe maître, de nouveau",
        "Contraseña maestra, otra vez"
    ),
    /// Creates.
    Create => ("Create", "Créer", "Crear"),
    /// Unlocks.
    Unlock => ("Unlock", "Ouvrir", "Abrir"),
    /// Title of the creation of a key.
    NewKeyTitle => ("New Ed25519 key", "Nouvelle clé Ed25519", "Nueva clave Ed25519"),
    /// The file name of a key.
    KeyName => (
        "File name, in ~/.ssh",
        "Nom du fichier, dans ~/.ssh",
        "Nombre del archivo, en ~/.ssh"
    ),
    /// The comment of a key.
    KeyComment => ("Comment (optional)", "Commentaire (facultatif)", "Comentario (opcional)"),
    /// The passphrase of a new key.
    PassphraseOptional => (
        "Passphrase (recommended)",
        "Phrase secrète (recommandée)",
        "Frase de contraseña (recomendada)"
    ),
    /// The same again.
    ConfirmPassphrase => (
        "Passphrase, again",
        "Phrase secrète, de nouveau",
        "Frase de contraseña, otra vez"
    ),
    /// Two entries differ.
    Mismatch => (
        "The two entries differ.",
        "Les deux saisies diffèrent.",
        "Las dos entradas son distintas."
    ),
    /// Menu about secrets.
    SecurityMenu => ("Security", "Sécurité", "Seguridad"),
    /// Shows the vault.
    ShowVault => ("Vault…", "Coffre…", "Cofre…"),
    /// Locks the vault at once.
    LockVault => ("Lock the vault", "Verrouiller le coffre", "Bloquear el cofre"),
    /// Asks for a new master password.
    ChangeMasterPassword => (
        "Change the master password…",
        "Changer le mot de passe maître…",
        "Cambiar la contraseña maestra…"
    ),
    /// Starts the vault over.
    ReplaceVault => (
        "Start the vault over…",
        "Recréer le coffre…",
        "Volver a crear el cofre…"
    ),
    /// Says that the master password is lost.
    ForgottenPassword => (
        "Forgotten password?",
        "Mot de passe oublié ?",
        "¿Olvidó la contraseña?"
    ),
    /// Title of the warning before the vault is started over.
    ForgottenVaultTitle => (
        "Start over with an empty vault?",
        "Repartir d’un coffre vide ?",
        "¿Empezar de nuevo con un cofre vacío?"
    ),
    /// What starting over loses.
    ForgottenVaultExplanation => (
        "A lost master password cannot be recovered. The new vault starts empty: what was remembered until now will no longer be offered.",
        "Un mot de passe maître perdu ne se retrouve pas. Le nouveau coffre part vide : ce qui était mémorisé ne sera plus proposé.",
        "Una contraseña maestra perdida no se puede recuperar. El cofre nuevo empieza vacío: lo recordado hasta ahora ya no se ofrecerá."
    ),
    /// What becomes of the former vault.
    FormerVaultKept => (
        "The former file is kept beside it, as vault.previous.toml, still sealed by its password.",
        "L’ancien fichier est gardé à côté, sous le nom vault.previous.toml, toujours chiffré par son mot de passe.",
        "El archivo anterior se conserva al lado, como vault.previous.toml, aún cifrado con su contraseña."
    ),
    /// That the vault kept before goes.
    FormerVaultReplaced => (
        "It takes the place of the one kept the previous time, which is erased.",
        "Il remplace celui gardé la fois précédente, qui est effacé.",
        "Sustituye al que se conservó la vez anterior, que se borra."
    ),
    /// Title of the creation of the vault taking the place of another.
    ReplaceVaultTitle => ("New empty vault", "Nouveau coffre vide", "Nuevo cofre vacío"),
    /// Title of the change of the master password.
    ChangePasswordTitle => (
        "Change the master password",
        "Changer le mot de passe maître",
        "Cambiar la contraseña maestra"
    ),
    /// The master password to be changed.
    CurrentPassword => (
        "Current master password",
        "Mot de passe maître actuel",
        "Contraseña maestra actual"
    ),
    /// The one taking its place.
    NewPassword => (
        "New master password",
        "Nouveau mot de passe maître",
        "Nueva contraseña maestra"
    ),
    /// The same again.
    NewPasswordAgain => (
        "New master password, again",
        "Nouveau mot de passe maître, de nouveau",
        "Nueva contraseña maestra, otra vez"
    ),
    /// Changes.
    Change => ("Change", "Changer", "Cambiar"),
    /// That changing the password turns Touch ID off.
    ChangeEndsTouchId => (
        "Touch ID will be turned off: enable it again in the vault afterwards.",
        "Touch ID sera désactivé : réactivez-le ensuite dans le coffre.",
        "Touch ID se desactivará: vuelva a activarlo después en el cofre."
    ),
    /// That the master password was changed.
    PasswordChanged => (
        "Master password changed",
        "Mot de passe maître changé",
        "Contraseña maestra cambiada"
    ),
    /// That Touch ID was turned off.
    TouchIdEnded => (
        "Touch ID is off. You can enable it again in the vault.",
        "Touch ID est désactivé. Vous pouvez le réactiver dans le coffre.",
        "Touch ID está desactivado. Puede volver a activarlo en el cofre."
    ),
    /// Shows the keys.
    ShowKeys => ("SSH keys…", "Clés SSH…", "Claves SSH…"),
    /// Title of the content of the vault.
    VaultTitle => ("Vault", "Coffre", "Cofre"),
    /// Title of the list of keys.
    KeysTitle => ("SSH keys", "Clés SSH", "Claves SSH"),
    /// Removes a secret from the vault.
    Forget => ("Forget", "Oublier", "Olvidar"),
    /// Confirms that removal.
    ConfirmForget => ("Confirm", "Confirmer l’oubli", "Confirmar"),
    /// Locks.
    Lock => ("Lock", "Verrouiller", "Bloquear"),
    /// Closes a list.
    Close => ("Close", "Fermer", "Cerrar"),
    /// Closes a page after writing what was changed in it.
    SaveAndClose => ("Save and close", "Enregistrer et fermer", "Guardar y cerrar"),
    /// Closes a list where several options were ticked.
    CloseList => ("Done", "Terminé", "Listo"),
    /// Copies the public key.
    CopyPublicKey => (
        "Copy the public key",
        "Copier la clé publique",
        "Copiar la clave pública"
    ),
    /// Creates a key.
    Generate => ("New key…", "Nouvelle clé…", "Nueva clave…"),
    /// The public key is on the clipboard.
    PublicKeyCopied => (
        "Public key copied.",
        "Clé publique copiée.",
        "Clave pública copiada."
    ),
    /// The vault holds nothing.
    VaultEmpty => (
        "Nothing is remembered yet.",
        "Rien n’est encore mémorisé.",
        "Todavía no se recuerda nada."
    ),
    /// No key was found.
    NoKeys => (
        "No key in ~/.ssh.",
        "Aucune clé dans ~/.ssh.",
        "No hay ninguna clave en ~/.ssh."
    ),
    /// The kind of a kept password.
    PasswordKind => ("Password", "Mot de passe", "Contraseña"),
    /// The kind of a kept Kerberos password.
    KerberosKind => ("Kerberos password", "Mot de passe Kerberos", "Contraseña de Kerberos"),
    /// What a new pane offers to open the palette, to find a server.
    PaneFind => ("Find a server…", "Chercher un serveur…", "Buscar un servidor…"),
    /// Opens the list of discovered servers.
    ShowServers => ("Home", "Accueil", "Inicio"),
    /// Title of the list of discovered servers.
    InventoryTitle => ("Inventory", "Inventaire", "Inventario"),
    /// The search of the server list.
    ServerSearch => ("Search", "Rechercher", "Buscar"),
    /// Reads the directory again.
    Refresh => ("Refresh", "Actualiser", "Actualizar"),
    /// Chooses the realm and directory.
    DirectoryButton => ("Directory settings…", "Réglages de l’annuaire…", "Ajustes del directorio…"),
    /// Confirms removals.
    RemoveThem => ("Remove them", "Les retirer", "Retirarlos"),
    /// Refuses removals.
    KeepThem => ("Keep them", "Les garder", "Conservarlos"),
    /// A server whose access rules were never read.
    Unverified => ("access not verified", "accès non vérifié", "acceso sin verificar"),
    /// Explains unverified servers.
    RulesUnread => (
        "The access rules could not be read: every host of the directory is listed.",
        "Les règles d’accès n’ont pas pu être lues : toutes les machines de l’annuaire sont listées.",
        "No se pudieron leer las reglas de acceso: se muestran todos los equipos del directorio."
    ),
    /// Title of the directory settings.
    DirectoryTitle => ("Server discovery", "Découverte des serveurs", "Descubrimiento de servidores"),
    /// The kind of the directory, chosen or recognised.
    KindLabel => ("Kind of directory", "Sorte d’annuaire", "Tipo de directorio"),
    /// The kind left to be recognised.
    RecognisedKind => ("Recognised", "Reconnue", "Reconocido"),
    /// Whether an Active Directory lists its Windows computers.
    WindowsLabel => (
        "Windows computers (Active Directory)",
        "Machines Windows (Active Directory)",
        "Equipos Windows (Active Directory)"
    ),
    /// Explains unverified servers of a directory without access rules.
    NoRulesPublished => (
        "Active Directory publishes no access rules: every computer is listed, none verified.",
        "Active Directory ne publie pas de règles d’accès : toutes les machines sont listées, aucune n’est vérifiée.",
        "Active Directory no publica reglas de acceso: se muestran todos los equipos, ninguno verificado."
    ),
    /// The realm chosen.
    RealmField => (
        "Realm (empty: that of the ticket)",
        "Royaume (vide : celui du ticket)",
        "Dominio (vacío: el del ticket)"
    ),
    /// The directory chosen.
    DirectoryField => (
        "Directory server, name[:port] (empty: found in the DNS)",
        "Serveur d’annuaire, nom[:port] (vide : trouvé par le DNS)",
        "Servidor de directorio, nombre[:puerto] (vacío: se busca en el DNS)"
    ),
    /// Saves settings.
    Save => ("Save", "Enregistrer", "Guardar"),
    /// The SHA-256 of a certificate.
    FingerprintHeading => ("Fingerprint", "Empreinte", "Huella"),
    /// Kerberos configuration.
    KerberosTitle => ("Kerberos configuration", "Configuration Kerberos", "Configuración de Kerberos"),
    /// Kerberos configuration.
    KerberosMenu => ("Kerberos configuration…", "Configuration Kerberos…", "Configuración de Kerberos…"),
    /// Kerberos configuration.
    KerberosExplanation => ("Written like krb5.conf, read before that of this computer. @cert:name stands for a certificate.", "Écrit comme krb5.conf, lu avant celui de cet ordinateur. @cert:nom désigne un certificat.", "Se escribe como krb5.conf y se lee antes que el del equipo. @cert:nombre designa un certificado."),
    /// Kerberos configuration.
    KerberosTextLabel => ("Text", "Texte", "Texto"),
    /// Kerberos configuration.
    KerberosSource => ("On this computer", "Sur cet ordinateur", "En este equipo"),
    /// Kerberos configuration.
    KerberosFirst => ("SGKterm first, then the computer", "SGKterm d’abord, puis l’ordinateur", "Primero SGKterm, luego el equipo"),
    /// Kerberos configuration.
    KerberosComputerOnly => ("The computer alone", "L’ordinateur seul", "Solo el equipo"),
    /// Kerberos configuration.
    KerberosIncludes => ("Warning: reads other files, which are not checked.", "Attention : lit d’autres fichiers, qui ne sont pas vérifiés.", "Atención: lee otros archivos, que no se comprueban."),
    /// Kerberos configuration.
    KerberosPlugins => ("Warning: loads code into SGKterm, which holds your vault.", "Attention : charge du code dans SGKterm, qui tient votre coffre.", "Atención: carga código en SGKterm, que guarda su cofre."),
    /// Kerberos configuration.
    KerberosLocalFile => ("Warning: a path written by hand goes as it is to your other computers, where the file may be missing. For a certificate, add it in Certificates and write @cert:name.", "Attention : un chemin écrit à la main part tel quel sur vos autres ordinateurs, où le fichier peut manquer. Pour un certificat, ajoutez-le dans Certificats et écrivez @cert:nom.", "Atención: una ruta escrita a mano va tal cual a sus otros equipos, donde el archivo puede faltar. Para un certificado, añádalo en Certificados y escriba @cert:nombre."),
    /// Kerberos configuration.
    KerberosTicketCache => ("Warning: default_ccache_name moves the ticket of SGKterm. Terminals and other programs do not read this text and may not see it, and the setting follows to your other computers. For this computer alone, use the ticket cache field of the ticket window.", "Attention : default_ccache_name déplace le ticket de SGKterm. Les terminaux et les autres programmes ne lisent pas ce texte et peuvent ne pas le voir, et le réglage suit sur vos autres ordinateurs. Pour ce seul ordinateur, utilisez le champ du cache de tickets dans la fenêtre du ticket.", "Atención: default_ccache_name mueve el billete de SGKterm. Los terminales y otros programas no leen este texto y pueden no verlo, y el ajuste va a sus otros equipos. Solo para este equipo, use el campo de la caché en la ventana del billete."),
    /// Kerberos configuration.
    KerberosReadWarnings => ("Read the warnings, then save again.", "Lisez les avertissements, puis enregistrez à nouveau.", "Lea las advertencias y guarde de nuevo."),
    /// Kerberos configuration.
    CertificatesButton => ("Certificates…", "Certificats…", "Certificados…"),
    /// Kerberos configuration.
    CertificatesTitle => ("Certificates of the realm", "Certificats du royaume", "Certificados del reino"),
    /// Kerberos configuration.
    CertificatesExplanation => ("Compare the fingerprint with the one your administrator gives.", "Comparez l’empreinte avec celle que donne votre administrateur.", "Compare la huella con la que da su administrador."),
    /// Kerberos configuration.
    CertificateName => ("Name", "Nom", "Nombre"),
    /// Kerberos configuration.
    CertificateNameHere => ("Name (empty: ca)", "Nom (vide : ca)", "Nombre (vacío: ca)"),
    /// Kerberos configuration.
    CertificateRole => ("Role", "Rôle", "Función"),
    /// Kerberos configuration.
    CertificateFile => ("File (PEM or DER)", "Fichier (PEM ou DER)", "Archivo (PEM o DER)"),
    /// Kerberos configuration.
    ExpectedFingerprint => ("Expected fingerprint (optional)", "Empreinte attendue (facultative)", "Huella esperada (opcional)"),
    /// Under the ticket, when the realm cannot be found.
    KerberosSuggested => ("If your realm is not found, Kerberos configuration can propose a model to complete.", "Si votre royaume n’est pas trouvé, la configuration Kerberos propose un modèle à compléter.", "Si no se encuentra su reino, la configuración de Kerberos propone un modelo para completar."),
    /// Kerberos configuration.
    CertificateServer => ("FreeIPA server (to download)", "Serveur FreeIPA (pour télécharger)", "Servidor FreeIPA (para descargar)"),
    /// Kerberos configuration.
    DownloadButton => ("Download", "Télécharger", "Descargar"),
    /// Kerberos configuration.
    ReadDirectoryButton => ("Read directory", "Lire l’annuaire", "Leer el directorio"),
    /// Kerberos configuration.
    CertificateSources => ("Add reads the file. A download is not protected: compare its fingerprint. The directory is read with your ticket.", "Ajouter lit le fichier. Un téléchargement n’est pas protégé : comparez son empreinte. L’annuaire est lu avec votre ticket.", "Añadir lee el archivo. Una descarga no está protegida: compare su huella. El directorio se lee con su billete."),
    /// Kerberos configuration.
    CertificateFetching => ("Fetching…", "Recherche en cours…", "Buscando…"),
    /// Kerberos configuration.
    CertificateNeedsTicket => ("A valid ticket is needed to read the directory.", "Un ticket valide est nécessaire pour lire l’annuaire.", "Hace falta un billete válido para leer el directorio."),
    /// Kerberos configuration.
    CertificateNoneFound => ("The directory publishes no certificate authority.", "L’annuaire ne publie aucune autorité de certification.", "El directorio no publica ninguna autoridad de certificación."),
    /// Kerberos configuration.
    AddCertificateTitle => ("Add a certificate", "Ajouter un certificat", "Añadir un certificado"),
    /// Said where tickets are asked for.
    KerberosWaiting => ("A received Kerberos configuration waits for you: open it.", "Une configuration Kerberos reçue vous attend : ouvrez-la.", "Una configuración de Kerberos recibida le espera: ábrala."),
    /// Kerberos configuration.
    AnchorRole => ("Authority", "Autorité", "Autoridad"),
    /// Kerberos configuration.
    IntermediateRole => ("Intermediate", "Intermédiaire", "Intermedia"),
    /// Kerberos configuration.
    CopyMarker => ("Copy @cert", "Copier @cert", "Copiar @cert"),
    /// Kerberos configuration.
    CopyFingerprint => ("Copy fingerprint", "Copier l’empreinte", "Copiar huella"),
    /// Kerberos configuration.
    TemplateIpa => ("FreeIPA template", "Modèle FreeIPA", "Plantilla FreeIPA"),
    /// Kerberos configuration.
    TemplateAd => ("AD template", "Modèle AD", "Plantilla AD"),
    /// Kerberos configuration.
    KerberosReceivedTitle => ("Kerberos configuration received", "Configuration Kerberos reçue", "Configuración de Kerberos recibida"),
    /// Kerberos configuration.
    KerberosReceivedExplanation => ("Another computer sent it. Servers and certificates chosen by someone else could receive your password: read before using it.", "Un autre ordinateur l’a envoyée. Des serveurs et certificats choisis par un tiers pourraient recevoir votre mot de passe : lisez avant de l’utiliser.", "La envió otro equipo. Servidores y certificados elegidos por otro podrían recibir su contraseña: léala antes de usarla."),
    /// Kerberos configuration.
    UseReceived => ("Use it here", "L’utiliser ici", "Usarla aquí"),
    /// The window of the settings.
    SettingsTitle => ("Settings", "Réglages", "Ajustes"),
    /// What the page of the language says.
    LanguageExplanation => ("The language of what is shown changes at the next start.", "La langue de l’affichage change au prochain démarrage.", "El idioma de la interfaz cambia al reiniciar."),
    /// What the page of the terminal says.
    HistoryExplanation => ("History: new terminals.", "Historique : nouveaux terminaux.", "Historial: terminales nuevos."),
    /// A button that opens a list to choose from.
    ChooseButton => ("Choose…", "Choisir…", "Elegir…"),
    /// A button that gives the text its usual size back.
    UsualSize => ("Usual", "Usuelle", "Usual"),
    /// What the page of the appearance says of the size of the text.
    TextSizeScope => (
        "The size changes the text of the terminals only, not the windows and menus. ⌘+ ⌘- ⌘0 (Ctrl+Shift++ - 0 on Linux) do the same from anywhere.",
        "La taille ne change que le texte des terminaux, pas les fenêtres ni les menus. ⌘+ ⌘- ⌘0 (Ctrl+Maj++ - 0 sous Linux) font de même, où que vous soyez.",
        "El tamaño solo cambia el texto de los terminales, no las ventanas ni los menús. ⌘+ ⌘- ⌘0 (Ctrl+Mayús++ - 0 en Linux) hacen lo mismo desde cualquier lugar."
    ),
    /// What the page of the security says.
    SecurityExplanation => (
        "The vault and the keys open in their own windows.",
        "Le coffre et les clés s’ouvrent dans leurs propres fenêtres.",
        "La caja fuerte y las claves se abren en sus propias ventanas."
    ),
    /// A category of the settings.
    CategoryGeneral => ("General", "Général", "General"),
    /// A category of the settings.
    CategoryAppearance => ("Appearance", "Apparence", "Apariencia"),
    /// A category of the settings.
    CategoryTerminal => ("Terminal", "Terminal", "Terminal"),
    /// A category of the settings.
    CategoryKeyboard => ("Keyboard", "Clavier", "Teclado"),
    /// A category of the settings.
    CategorySecurity => ("Security", "Sécurité", "Seguridad"),
    /// A category of the settings.
    CategoryKerberos => ("Kerberos", "Kerberos", "Kerberos"),
    /// A category of the settings.
    CategoryAdvanced => ("Advanced", "Avancé", "Avanzado"),
    /// The size of the text of the terminals, a setting.
    TextSizeSetting => ("Text size of the terminals", "Taille du texte des terminaux", "Tamaño del texto de los terminales"),
    /// The box asking to follow the commands of servers.
    FollowServersToggle => (
        "Follow the commands of servers",
        "Suivre les commandes des serveurs",
        "Seguir los comandos de los servidores"
    ),
    /// What ticking it does.
    FollowServersHint => (
        "A hidden line is typed in their bash and zsh, which lets you go from one command to another, copy them, be told when they end, and run those of agents. bash removes it from its history, zsh only if told to ignore lines starting with a space: check your rules allow it.",
        "Une ligne cachée est tapée dans leurs bash et zsh, qui permet de passer d’une commande à l’autre, de les copier, d’être prévenu de leur fin et d’exécuter celles des agents. bash la retire de son historique, zsh seulement s’il ignore les lignes commençant par une espace : vérifiez que vos règles l’autorisent.",
        "Se escribe una línea oculta en sus bash y zsh, que permite pasar de un comando a otro, copiarlos, ser avisado cuando terminan y ejecutar los de los agentes. bash la quita de su historial, zsh solo si ignora las líneas que empiezan por un espacio: compruebe que sus reglas lo permiten."
    ),
    /// Whether SGKterm makes shells signal their commands.
    ShellMarksToggle => (
        "Have bash and zsh signal their commands",
        "Faire signaler leurs commandes par bash et zsh",
        "Hacer que bash y zsh señalen sus comandos"
    ),
    /// The line of the menu that opens it.
    SettingsMenu => ("Settings…", "Réglages…", "Ajustes…"),
    /// What the window of the settings says of itself.
    SettingsExplanation => ("Language: next start. History: new terminals.", "Langue : au prochain démarrage. Historique : nouveaux terminaux.", "Idioma: al reiniciar. Historial: terminales nuevos."),
    /// The lines kept above a terminal.
    HistoryField => ("History lines", "Lignes d’historique", "Líneas de historial"),
    /// The wait before a command of a local terminal is told of.
    NotifyField => ("Local: notify when a command ends after (seconds)", "Local : prévenir à la fin d’une commande de plus de (secondes)", "Local: avisar al terminar un comando de más de (segundos)"),
    /// What that field needs.
    NotifyHint => ("Empty: never notify.", "Vide : ne jamais prévenir.", "Vacío: no avisar nunca."),
    /// The wait before a command of a server is told of.
    NotifySshField => ("SSH: notify when a command ends after (seconds)", "SSH : prévenir à la fin d’une commande de plus de (secondes)", "SSH: avisar al terminar un comando de más de (segundos)"),
    /// What that field needs, and what filling it in does.
    NotifySshHint => ("Empty: never. The commands of the server must be followed, see the box below.", "Vide : jamais. Les commandes du serveur doivent être suivies, voir la case plus bas.", "Vacío: nunca. Los comandos del servidor deben seguirse, véase la casilla de abajo."),
    /// Said when the system does not let the application notify.
    NotificationsRefused => ("SGKterm is not allowed to notify. Allow it in System Settings, Notifications, SGKterm.", "SGKterm n’a pas le droit de notifier. Autorisez-le dans Réglages Système, Notifications, SGKterm.", "SGKterm no puede enviar notificaciones. Permítalo en Ajustes del Sistema, Notificaciones, SGKterm."),
    /// The time without activity after which the vault locks.
    LockField => ("Lock the vault after (minutes)", "Verrouiller le coffre après (minutes)", "Bloquear la caja fuerte tras (minutos)"),
    /// What that field needs.
    LockHint => ("Empty: never by itself (it still locks before the computer sleeps).", "Vide : jamais de lui-même (il se verrouille quand même avant la veille).", "Vacío: nunca por sí mismo (se bloquea igualmente antes de suspender)."),
    /// The SSH agent of the application.
    AgentField => ("SSH agent (socket)", "Agent SSH (socket)", "Agente SSH (socket)"),
    /// What the SSH agent field takes.
    AgentHint => (
        "Absolute path, ~/ then a path, or none. Empty: the agent the application inherited (SSH_AUTH_SOCK).",
        "Chemin absolu, ~/ puis un chemin, ou none. Vide : l’agent hérité par l’application (SSH_AUTH_SOCK).",
        "Ruta absoluta, ~/ y una ruta, o none. Vacío: el agente heredado por la aplicación (SSH_AUTH_SOCK)."
    ),
    /// The authority of the Kerberos realm.
    AuthorityField => ("Kerberos realm authority (file)", "Autorité du royaume Kerberos (fichier)", "Autoridad del reino Kerberos (archivo)"),
    /// The language of the interface.
    LanguageChoice => ("Language", "Langue", "Idioma"),
    /// The language the system speaks.
    SystemLanguage => ("That of the system", "Celle du système", "El del sistema"),
    /// Which servers get the ticket.
    DelegationChoice => ("Delegation of the Kerberos ticket", "Délégation du ticket Kerberos", "Delegación del ticket Kerberos"),
    /// None of them.
    DelegationNever => ("Never", "Jamais", "Nunca"),
    /// Those the realm trusts.
    DelegationTrusted => ("Servers the realm trusts", "Serveurs de confiance du royaume", "Servidores de confianza del reino"),
    /// What Option sends.
    OptionMetaToggle => ("Option key acts as Alt (it no longer types { [ | …)", "La touche Option agit comme Alt (elle ne tape plus { [ | …)", "La tecla Opción actúa como Alt (ya no escribe { [ | …)"),
    /// Something that is not a number.
    NotANumber => ("Write a whole number.", "Écrivez un nombre entier.", "Escriba un número entero."),
    /// The button to the highlighted words.
    HighlightedWords => ("Highlighted words…", "Mots surlignés…", "Palabras resaltadas…"),
    /// The command that chooses the font of the terminals.
    Fonts => ("Fonts…", "Fontes…", "Fuentes…"),
    /// Menu item: the text of the terminals gets larger.
    TextLarger => ("Larger terminal text", "Texte du terminal plus grand", "Texto del terminal más grande"),
    /// Menu item: the text of the terminals gets smaller.
    TextSmaller => ("Smaller terminal text", "Texte du terminal plus petit", "Texto del terminal más pequeño"),
    /// Menu item: the text of the terminals returns to its usual size.
    TextUsual => ("Usual terminal text size", "Taille usuelle du texte du terminal", "Tamaño usual del texto del terminal"),
    /// The placeholder of the search among fonts.
    FontsSearch => ("Search a font…", "Chercher une fonte…", "Buscar una fuente…"),
    /// The title of the choice of the font.
    FontsTitle => ("Terminal font", "Fonte du terminal", "Fuente del terminal"),
    /// How the list of fonts is narrowed down.
    FontsSearchHint => (
        "Only fonts whose letters all have the same width are listed, as a terminal needs.",
        "Seules les fontes dont toutes les lettres ont la même largeur sont listées, comme un terminal l'exige.",
        "Solo se listan las fuentes cuyas letras tienen todas el mismo ancho, como exige un terminal."
    ),
    /// The box that lists every font, not only those a terminal suits.
    FontsShowAll => ("Show all fonts", "Afficher toutes les fontes", "Mostrar todas las fuentes"),
    /// What to expect of a font whose letters differ in width.
    FontsAllWarning => (
        "A font whose letters differ in width misaligns the columns of a terminal and its cursor.",
        "Une fonte dont les lettres ont des largeurs différentes décale les colonnes d'un terminal et son curseur.",
        "Una fuente cuyas letras tienen anchos distintos desalinea las columnas de un terminal y su cursor."
    ),
    /// Said of a font whose letters differ in width.
    FontNotFixed => ("not fixed-width", "chasse variable", "ancho variable"),
    /// Said when a form is left by a click beside it while it holds changes.
    UnsavedChanges => (
        "Unsaved changes. Click outside again to discard them, or save them first.",
        "Modifications non enregistrées. Cliquez à nouveau à l'extérieur pour les abandonner, ou enregistrez-les d'abord.",
        "Cambios sin guardar. Haga clic de nuevo fuera para descartarlos, o guárdelos antes."
    ),
    /// The button that makes the identity selected the default one of the server
    /// or of the folder the list was opened from.
    UseAsDefault => ("Use by default", "Utiliser par défaut", "Usar por defecto"),
    /// No font holds what was typed.
    FontsNone => ("No font matches.", "Aucune fonte ne correspond.", "Ninguna fuente coincide."),
    /// Said of the font shipped with the application.
    FontShipped => ("shipped", "fournie", "incluida"),
    /// A line of text to judge a font by: letters easily mistaken, brackets, an arrow.
    FontSample => (
        "The quick brown fox 0O 1lI {}[]() -> != été",
        "Portez ce vieux whisky 0O 1lI {}[]() -> != été",
        "El veloz zorro 0O 1lI {}[]() -> != été"
    ),
    /// The window of the highlighted words.
    HighlightsTitle => ("Highlighted words", "Mots surlignés", "Palabras resaltadas"),
    /// What highlighting does.
    HighlightsExplanation => ("Coloured in terminals. Nothing is saved before “Save” in the settings.", "Colorés dans les terminaux. Rien n’est écrit avant « Enregistrer » dans les réglages.", "Coloreadas en los terminales. Nada se guarda antes de «Guardar» en los ajustes."),
    /// The column of the words.
    WordHeading => ("Word", "Mot", "Palabra"),
    /// The column of the colours.
    ColourHeading => ("Colour", "Couleur", "Color"),
    /// How a word is found.
    WordHint => ("In lower case, found whatever its case.", "En minuscules, trouvé quelle que soit la casse.", "En minúsculas, se encuentra con cualquier grafía."),
    /// A word that cannot be highlighted.
    WordRefused => ("A word of 1 to 128 characters.", "Un mot de 1 à 128 caractères.", "Una palabra de 1 a 128 caracteres."),
    /// Adds a word.
    AddWord => ("Add…", "Ajouter…", "Añadir…"),
    /// Changes a word.
    EditWord => ("Edit…", "Modifier…", "Editar…"),
    /// Takes words out.
    RemoveWord => ("Remove", "Retirer", "Quitar"),
    /// Goes back to the settings.
    Done => ("Back", "Retour", "Volver"),
    /// The title of a word being added.
    AddWordTitle => ("Add a word", "Ajouter un mot", "Añadir una palabra"),
    /// The title of a word being changed.
    EditWordTitle => ("Edit the word", "Modifier le mot", "Editar la palabra"),
    /// Red.
    ColourRed => ("Red", "Rouge", "Rojo"),
    /// Green.
    ColourGreen => ("Green", "Vert", "Verde"),
    /// Yellow.
    ColourYellow => ("Yellow", "Jaune", "Amarillo"),
    /// Blue.
    ColourBlue => ("Blue", "Bleu", "Azul"),
    /// Magenta.
    ColourMagenta => ("Magenta", "Magenta", "Magenta"),
    /// Cyan.
    ColourCyan => ("Cyan", "Cyan", "Cian"),
    /// Every server, in the tree.
    AllServers => ("All servers", "Tous les serveurs", "Todos los servidores"),
    /// The folder discovered servers arrive in.
    Unsorted => ("Unsorted", "À classer", "Por clasificar"),
    /// What holds the folders.
    TopFolder => ("(top)", "(racine)", "(raíz)"),
    /// Adds a server.
    NewServer => ("New server", "Nouveau serveur", "Nuevo servidor"),
    /// The title of the form of a server.
    EditServer => ("Edit server", "Modifier le serveur", "Editar servidor"),
    /// Changes a server.
    EditButton => ("Edit", "Modifier", "Editar"),
    /// Makes a new server from the chosen one.
    CopyServerButton => ("Duplicate", "Dupliquer", "Duplicar"),
    /// Puts servers elsewhere.
    MoveButton => ("Move", "Déplacer", "Mover"),
    /// Removes servers.
    DeleteButton => ("Delete", "Supprimer", "Eliminar"),
    /// Makes a folder.
    NewFolder => ("New folder", "Nouveau dossier", "Nueva carpeta"),
    /// Changes a folder.
    EditFolder => ("Edit folder", "Modifier le dossier", "Editar carpeta"),
    /// Removes a folder.
    DeleteFolder => ("Delete folder", "Supprimer le dossier", "Eliminar carpeta"),
    /// A name.
    NameLabel => ("Name", "Nom", "Nombre"),
    /// An address.
    AddressLabel => ("Address", "Adresse", "Dirección"),
    /// An account.
    AccountLabel => ("Account", "Compte", "Cuenta"),
    /// A port.
    PortLabel => ("Port", "Port", "Puerto"),
    /// Jump hosts.
    JumpHostsLabel => ("Go through (jump hosts)", "Passer par (rebond)", "Pasar por (salto)"),
    /// A key file.
    KeyFileLabel => ("Key file", "Fichier de clé", "Archivo de clave"),
    /// A folder.
    FolderLabel => ("Folder", "Dossier", "Carpeta"),
    /// The folder holding another.
    ParentFolder => ("Parent folder", "Dossier parent", "Carpeta superior"),
    /// The ways of signing in, in order.
    SignInOrder => ("Sign-in order", "Ordre de connexion", "Orden de acceso"),
    /// The delegation of the ticket.
    DelegationLabel => (
        "Ticket delegation",
        "Délégation du ticket",
        "Delegación del ticket"
    ),
    /// The alert colour.
    ColourLabel => ("Colour", "Couleur", "Color"),
    /// Left to the folders above.
    Inherited => ("Inherited", "Hérité", "Heredado"),
    /// Label of the setting lending the SSH agent to a server.
    AgentDetail => ("SSH agent", "Agent SSH", "Agente SSH"),
    /// Asks for the SSH agent of a server or folder.
    AgentLabel => (
        "SSH agent (socket path, ~/…, or \"none\")",
        "Agent SSH (chemin du socket, ~/…, ou « none »)",
        "Agente SSH (ruta del socket, ~/…, o \"none\")"
    ),
    /// Lends the agent.
    AgentForwardingLabel => ("Agent forwarding", "Transfert d’agent", "Reenvío del agente"),
    /// What marking a server sensitive does.
    SensitiveNote => (
        "Asks before it takes part in what reaches several servers at once: synchronized input, snippets, a command on a folder or a tag.",
        "Demande avant qu’il participe à ce qui touche plusieurs serveurs à la fois : saisie synchronisée, extraits, commande sur un dossier ou une étiquette.",
        "Pide confirmación antes de que participe en lo que llega a varios servidores a la vez: escritura sincronizada, fragmentos, orden a una carpeta o etiqueta."
    ),
    /// Names the choice marking a server sensitive.
    SensitiveLabel => ("Sensitive server", "Serveur sensible", "Servidor sensible"),
    /// Menu holding the commands about panes.
    PaneMenu => ("Pane", "Panneau", "Panel"),
    /// Menu holding the lists: inventory, workspaces, snippets and tunnels.
    ToolsMenu => ("Tools", "Outils", "Herramientas"),
    /// Opens the list of tunnels.
    ShowTunnels => ("Tunnels…", "Tunnels…", "Túneles…"),
    /// Title of the list of tunnels.
    TunnelsTitle => ("Tunnels", "Tunnels", "Túneles"),
    /// Opens the files of the server of a pane.
    ShowFiles => ("Files…", "Fichiers…", "Archivos…"),
    /// Why the files are not offered to a tab of several panes.
    FilesOnePane => (
        "Files: only in a tab with a single pane",
        "Fichiers : seulement dans un onglet à un seul panneau",
        "Archivos: solo en una pestaña con un único panel"
    ),
    /// Title of the panel of files.
    FilesTitle => ("Files", "Fichiers", "Archivos"),
    /// Said while a folder is awaited.
    FilesReading => ("Reading the folder…", "Lecture du dossier…", "Leyendo la carpeta…"),
    /// Said of a folder holding nothing.
    FilesEmpty => (
        "This folder is empty.",
        "Ce dossier est vide.",
        "Esta carpeta está vacía."
    ),
    /// Said of a folder too large, or too slow, to be listed whole.
    FilesCut => (
        "Only part of this folder is listed.",
        "Seule une partie de ce dossier est listée.",
        "Solo se muestra una parte de esta carpeta."
    ),
    /// Goes to the folder holding the one shown.
    FilesUp => ("Parent folder", "Dossier parent", "Carpeta superior"),
    /// Goes to the folder the server puts the account in.
    FilesHome => (
        "Folder of the account",
        "Dossier du compte",
        "Carpeta de la cuenta"
    ),
    /// Reads the folder shown anew.
    FilesRefresh => ("Read again", "Relire", "Volver a leer"),
    /// Title of the question asking the new name of something of a server.
    RenameFileTitle => ("Rename", "Renommer", "Renombrar"),
    /// Title of the question asking the name of a new folder of a server.
    NewFolderTitle => ("New folder", "Nouveau dossier", "Nueva carpeta"),
    /// The button making a folder.
    CreateButton => ("Create", "Créer", "Crear"),
    /// Said of the button going to the folder of the terminal, when the shell
    /// said none.
    FilesTerminalUnsaid => (
        "The shell does not say which folder it is in.",
        "Le shell ne dit pas dans quel dossier il se trouve.",
        "El shell no indica en qué carpeta está."
    ),
    /// Said of a transfer that waits its turn.
    TransferWaiting => (
        "Waiting",
        "En attente",
        "En espera"
    ),
    /// Said of it before the first byte.
    TransferStarting => (
        "Starting…",
        "Démarrage…",
        "Iniciando…"
    ),
    /// Said of it once asked to stop.
    TransferStopping => (
        "Stopping…",
        "Arrêt…",
        "Deteniendo…"
    ),
    /// Said of a transfer that arrived.
    TransferDone => (
        "Done",
        "Terminé",
        "Terminado"
    ),
    /// Said of one whose source was written to meanwhile.
    TransferDoneChanged => (
        "Done, but the source changed meanwhile: compare the two.",
        "Terminé, mais la source a changé entre-temps : comparez les deux.",
        "Terminado, pero el origen cambió entretanto: compare ambos."
    ),
    /// Said of a file left at the user’s choice.
    TransferSkipped => (
        "Skipped",
        "Ignoré",
        "Omitido"
    ),
    /// Said of a transfer the user stopped.
    TransferStopped => (
        "Stopped",
        "Arrêté",
        "Detenido"
    ),
    /// Said of one the end of the session cut short.
    TransferCut => (
        "The session ended before the end.",
        "La session s’est terminée avant la fin.",
        "La sesión terminó antes del final."
    ),
    /// Asked when the server holds the name already.
    TransferTakenThere => (
        "The server already has a file of that name.",
        "Le serveur a déjà un fichier de ce nom.",
        "El servidor ya tiene un archivo con ese nombre."
    ),
    /// Asked when the file of the server changed since it was opened to edit.
    TransferChanged => (
        "The file changed on the server since you opened it.",
        "Le fichier a changé sur le serveur depuis son ouverture.",
        "El archivo cambió en el servidor desde que lo abrió."
    ),
    /// Asked when the folder chosen holds the name already.
    TransferTakenHere => (
        "The folder already has a file of that name.",
        "Le dossier a déjà un fichier de ce nom.",
        "La carpeta ya tiene un archivo con ese nombre."
    ),
    /// Asked when this disk takes no such name.
    TransferNameRefused => (
        "This disk takes no such name.",
        "Ce disque ne prend pas ce nom.",
        "Este disco no admite ese nombre."
    ),
    /// Said of the choice to go on with a part left: what is checked, and that it
    /// proves nothing more.
    TransferResumeNote => (
        "Going on checks that the file has the same size and date, and that the last 64 KiB of what was kept match. That is not a proof of the rest.",
        "Reprendre vérifie que le fichier a même taille et même date, et que les derniers 64 Kio gardés coïncident. Ce n’est pas une preuve pour le reste.",
        "Continuar comprueba que el archivo tiene el mismo tamaño y fecha, y que los últimos 64 KiB conservados coinciden. No es una prueba del resto."
    ),
    /// Asked when what an earlier transfer left does not match the file.
    TransferMismatch => (
        "What an earlier transfer left does not match this file. It can only be started again.",
        "Ce qu’un transfert précédent a laissé ne correspond pas à ce fichier. On ne peut que recommencer.",
        "Lo que dejó una transferencia anterior no coincide con este archivo. Solo se puede empezar de nuevo."
    ),
    /// Asked when an earlier transfer left a part of the file.
    TransferPartial => (
        "An earlier transfer left part of this file. Starting again drops it.",
        "Un transfert précédent a laissé une partie de ce fichier. Recommencer l’efface.",
        "Una transferencia anterior dejó parte de este archivo. Empezar de nuevo la borra."
    ),
    /// Goes into the folder chosen.
    FilesOpen => (
        "Open",
        "Ouvrir",
        "Abrir"
    ),
    /// Opens the file chosen to edit it, writing it back when saved.
    FilesEdit => ("Edit", "Modifier", "Editar"),
    /// Fetches the file chosen.
    FilesFetch => (
        "Fetch…",
        "Récupérer…",
        "Descargar…"
    ),
    /// Sends files into the folder shown.
    FilesSend => ("Send…", "Envoyer…", "Enviar…"),
    /// Sends a folder, where files and folders are chosen apart.
    FilesSendFolder => ("Send a folder…", "Envoyer un dossier…", "Enviar una carpeta…"),
    /// Remembers the chosen file or folder, to copy it into a folder.
    FilesCopy => ("Copy", "Copier", "Copiar"),
    /// Copies what was remembered into the folder shown.
    FilesPaste => ("Paste here", "Coller ici", "Pegar aquí"),
    /// Gives the chosen entry another name.
    FilesRename => ("Rename…", "Renommer…", "Renombrar…"),
    /// Makes a folder in the folder shown.
    FilesNewFolder => ("New folder…", "Nouveau dossier…", "Nueva carpeta…"),
    /// Removes the chosen file or folder from the server, after asking.
    FilesDelete => ("Delete…", "Supprimer…", "Eliminar…"),
    /// Title of the list of transfers.
    TransfersTitle => (
        "Transfers",
        "Transferts",
        "Transferencias"
    ),
    /// Takes off the list what is over.
    TransfersClear => (
        "Clear what is over",
        "Effacer les terminés",
        "Quitar las terminadas"
    ),
    /// Stops a transfer.
    TransferStop => (
        "Stop",
        "Arrêter",
        "Detener"
    ),
    /// Has a transfer tried again.
    TransferRetry => (
        "Try again",
        "Réessayer",
        "Reintentar"
    ),
    /// Has an answer hold for the files chosen together.
    TransferForAll => (
        "Same answer for the files chosen together",
        "Même réponse pour les fichiers choisis ensemble",
        "Misma respuesta para los archivos elegidos juntos"
    ),
    /// Asked before closing a terminal transferring files.
    CutTransfersTitle => (
        "Close and stop the transfers?",
        "Fermer et arrêter les transferts ?",
        "¿Cerrar y detener las transferencias?"
    ),
    /// Asked before the application ends while files are being transferred.
    QuitTransfersTitle => (
        "Quit and stop the transfers?",
        "Quitter et arrêter les transferts ?",
        "¿Salir y detener las transferencias?"
    ),
    /// Said when no private folder could be made to edit a file.
    EditNoFolder => (
        "No private folder could be made to edit this file.",
        "Aucun dossier privé n’a pu être créé pour modifier ce fichier.",
        "No se pudo crear una carpeta privada para editar este archivo."
    ),
    /// Said when the file to edit could not be fetched.
    EditNotFetched => (
        "The file to edit could not be fetched.",
        "Le fichier à modifier n’a pas pu être récupéré.",
        "No se pudo descargar el archivo que se iba a editar."
    ),
    /// Asked once the first time an edited file is saved.
    EditWayTitle => (
        "How is the file to be written back to the server?",
        "Comment réécrire le fichier sur le serveur ?",
        "¿Cómo se debe escribir de nuevo el archivo en el servidor?"
    ),
    /// Said under it: the choice holds until the file is closed.
    EditWayBody => (
        "The choice holds for the next saves of this file. The file of the server is left alone if it changed since you opened it, until you say what to do.",
        "Ce choix vaut pour les prochains enregistrements de ce fichier. Le fichier du serveur n’est pas touché s’il a changé depuis l’ouverture, tant que vous n’avez pas dit quoi faire.",
        "La elección vale para los siguientes guardados de este archivo. El archivo del servidor no se toca si cambió desde que lo abrió, hasta que usted diga qué hacer."
    ),
    /// Writes back by renaming.
    EditByRename => ("Replace by renaming", "Remplacer par renommage", "Reemplazar renombrando"),
    /// Writes back over the file.
    EditInPlace => ("Write over it", "Écrire sur place", "Sobrescribir"),
    /// What closing it costs.
    CutTransfersBody => (
        "Files are still being transferred, or wait for your answer. What is not over will not be.",
        "Des fichiers sont en cours de transfert, ou attendent votre réponse. Ce qui n’est pas terminé ne le sera pas.",
        "Hay archivos transfiriéndose o esperando su respuesta. Lo que no ha terminado no se completará."
    ),
    /// Closes it nonetheless.
    CutTransfersButton => (
        "Close",
        "Fermer",
        "Cerrar"
    ),
    /// Asks what to do with the `tmux` session of a server being left.
    EndTmuxTitle => (
        "End the tmux session?",
        "Terminer la session tmux ?",
        "¿Terminar la sesión tmux?"
    ),
    /// Ends the `tmux` session on the server.
    EndTmuxEnd => ("End it", "La terminer", "Terminarla"),
    /// Leaves the `tmux` session on the server, to resume it later.
    EndTmuxKeep => ("Keep it", "La garder", "Mantenerla"),
    /// Asks a server for its files.
    FilesBrowse => ("Show the files", "Voir les fichiers", "Ver los archivos"),
    /// Said by the panel of files when no server is in front of it.
    FilesNoServer => (
        "Choose the terminal of a server to see its files.",
        "Choisissez le terminal d’un serveur pour voir ses fichiers.",
        "Elija el terminal de un servidor para ver sus archivos."
    ),
    /// Said by it while the connection opens.
    FilesWaiting => (
        "Waiting for the connection…",
        "En attente de la connexion…",
        "Esperando la conexión…"
    ),
    /// Said by it once the session ended.
    FilesOver => (
        "The session is over.",
        "La session est terminée.",
        "La sesión ha terminado."
    ),
    /// Says the keys of the panel of files.
    FilesKeys => (
        "↩ opens · ⌫ parent folder · ⌦ delete · Esc: terminal · drop files here to send",
        "↩ ouvre · ⌫ dossier parent · ⌦ supprime · Échap : terminal · déposez des fichiers ici pour les envoyer",
        "↩ abre · ⌫ carpeta superior · ⌦ elimina · Esc: terminal · suelte archivos aquí para enviarlos"
    ),
    /// Said when there is no tunnel.
    NoTunnels => (
        "No tunnel yet. Those of your SSH configuration would be listed here too.",
        "Aucun tunnel. Ceux de votre configuration SSH paraîtraient aussi ici.",
        "Todavía no hay túneles. Aquí aparecerían también los de su configuración SSH."
    ),
    /// Starts the chosen tunnel.
    StartButton => ("Start", "Démarrer", "Iniciar"),
    /// Stops the chosen tunnel.
    StopButton => ("Stop", "Arrêter", "Detener"),
    /// Answers what a tunnel asks.
    AnswerButton => ("Answer…", "Répondre…", "Responder…"),
    /// Title of the form of a new tunnel.
    NewTunnelTitle => ("New tunnel", "Nouveau tunnel", "Nuevo túnel"),
    /// Title of the form of a tunnel.
    EditTunnelTitle => ("Edit the tunnel", "Modifier le tunnel", "Modificar el túnel"),
    /// Labels the name of a tunnel.
    TunnelNameField => ("Name", "Nom", "Nombre"),
    /// Labels the server of a tunnel.
    TunnelServerField => (
        "Through the server (name or account@address:port)",
        "Par le serveur (nom, ou compte@adresse:port)",
        "A través del servidor (nombre o cuenta@dirección:puerto)"
    ),
    /// Labels the port a tunnel listens on.
    TunnelPortField => (
        "Listening port (empty for any)",
        "Port d’écoute (vide : n’importe lequel)",
        "Puerto de escucha (vacío: cualquiera)"
    ),
    /// Labels where a tunnel leads.
    TunnelDestinationField => (
        "Destination (host:port, unused by a proxy)",
        "Destination (hôte:port, sans objet pour un proxy)",
        "Destino (equipo:puerto, no usado por un proxy)"
    ),
    /// Labels the address a tunnel listens on.
    TunnelListenField => (
        "Listening address (optional: this computer only)",
        "Adresse d’écoute (facultative : en local seulement)",
        "Dirección de escucha (opcional: solo local)"
    ),
    /// Labels the kind of a tunnel.
    TunnelKindField => ("Kind", "Sens", "Tipo"),
    /// Says what each kind does.
    TunnelKindHint => (
        "Local: from this computer to a destination seen by the server. Remote: from the server to here. Proxy: SOCKS 5 on this computer.",
        "Local : d’ici vers une destination vue du serveur. Distant : du serveur vers ici. Proxy : SOCKS 5 sur ce poste.",
        "Local: desde aquí a un destino visto por el servidor. Remoto: del servidor hacia aquí. Proxy: SOCKS 5 en este equipo."
    ),
    /// A tunnel from this computer.
    LocalKind => ("Local", "Local", "Local"),
    /// A tunnel from the server.
    RemoteKind => ("Remote", "Distant", "Remoto"),
    /// A proxy.
    DynamicKind => ("Dynamic (proxy)", "Dynamique (proxy)", "Dinámico (proxy)"),
    /// Title of the question before listening beyond this computer.
    ExposeTitle => (
        "Listen beyond this computer?",
        "Écouter au-delà du poste ?",
        "¿Escuchar fuera del equipo?"
    ),
    /// Moves the selection to the clipboard.
    Cut => ("Cut", "Couper", "Cortar"),
    /// Opens the list of snippets.
    ShowSnippets => ("Snippets…", "Snippets…", "Fragmentos…"),
    /// Title of the list of snippets.
    SnippetsTitle => ("Snippets", "Snippets", "Fragmentos"),
    /// Said where nothing is searched yet.
    SnippetSearch => (
        "Search: words, tag:…, folder:…",
        "Rechercher : mots, tag:…, folder:…",
        "Buscar: palabras, tag:…, folder:…"
    ),
    /// Said when no snippet answers.
    NoSnippets => ("No snippet.", "Aucun snippet.", "Ningún fragmento."),
    /// Says the keys of the panel of tunnels.
    TunnelKeys => (
        "↩ starts or stops · Esc: terminal",
        "↩ démarre ou arrête · Échap : terminal",
        "↩ inicia o detiene · Esc: terminal"
    ),
    /// Says the keys of the panel of snippets.
    SnippetKeys => (
        "↩ inserts · ⌘↩ executes · Esc: terminal",
        "↩ insère · ⌘↩ exécute · Échap : terminal",
        "↩ inserta · ⌘↩ ejecuta · Esc: terminal"
    ),
    /// Writes a snippet in the terminal.
    InsertButton => ("Insert", "Insérer", "Insertar"),
    /// Writes a snippet in the terminal and types Return.
    ExecuteButton => ("Execute", "Exécuter", "Ejecutar"),
    /// Makes a snippet.
    NewSnippetButton => ("New…", "Nouveau…", "Nuevo…"),
    /// Title of the form of a new snippet.
    NewSnippetTitle => ("New snippet", "Nouveau snippet", "Nuevo fragmento"),
    /// Title of the form of a snippet.
    EditSnippetTitle => ("Edit the snippet", "Modifier le snippet", "Modificar el fragmento"),
    /// Labels the name of a snippet.
    SnippetNameField => ("Name", "Nom", "Nombre"),
    /// Labels the folder of a snippet.
    SnippetFolderField => ("Folder", "Dossier", "Carpeta"),
    /// Says how the folders of a snippet are written.
    SnippetFolderHint => (
        "Optional; folders are separated by /.",
        "Facultatif ; les dossiers se séparent par /.",
        "Opcional; las carpetas se separan con /."
    ),
    /// Says how variables are written.
    SnippetVariablesHint => (
        "{{name}} asks for a value, {{name:value}} proposes one, {{name|secret}} hides it. \\{{ writes braces. ⌘ Return saves.",
        "{{nom}} demande une valeur, {{nom:valeur}} en propose une, {{nom|secret}} la masque. \\{{ écrit des accolades. ⌘ Entrée enregistre.",
        "{{nombre}} pide un valor, {{nombre:valor}} propone uno, {{nombre|secret}} lo oculta. \\{{ escribe llaves. ⌘ Intro guarda."
    ),
    /// Says that values are not protected.
    ValuesAsTyped => (
        "Values are inserted as typed, without protection for the shell. Secrets are not kept.",
        "Les valeurs sont insérées telles quelles, sans protection pour l’interpréteur. Les secrets ne sont pas gardés.",
        "Los valores se insertan tal cual, sin protección para el intérprete. Los secretos no se guardan."
    ),
    /// Title of the question before lines run.
    WouldRunTitle => ("Run these lines?", "Exécuter ces lignes ?", "¿Ejecutar estas líneas?"),
    /// Says why inserting would run.
    WouldRunExplanation => (
        "A terminal here cannot be told that text is pasted: inserting these lines would run them.",
        "Un terminal visé ne distingue pas un collage : insérer ces lignes les exécuterait.",
        "Un terminal de destino no distingue lo pegado: insertar estas líneas las ejecutaría."
    ),
    /// Opens the list of workspaces.
    ShowWorkspaces => ("Workspaces…", "Espaces de travail…", "Espacios de trabajo…"),
    /// Title of the list of workspaces.
    WorkspacesTitle => ("Workspaces", "Espaces de travail", "Espacios de trabajo"),
    /// Said when no workspace was saved.
    NoWorkspaces => (
        "No workspace yet. Save the tab shown to open it again at once.",
        "Aucun espace de travail. Enregistrez l’onglet affiché pour le rouvrir d’un geste.",
        "Todavía no hay espacios de trabajo. Guarde la pestaña mostrada para reabrirla de una vez."
    ),
    /// Opens the chosen workspace.
    OpenButton => ("Open", "Ouvrir", "Abrir"),
    /// Saves the tab shown as a workspace.
    SaveTab => ("Save this tab…", "Enregistrer cet onglet…", "Guardar esta pestaña…"),
    /// Renames the chosen workspace.
    RenameButton => ("Rename…", "Renommer…", "Renombrar…"),
    /// Asks a second time before removing.
    ConfirmRemove => ("Confirm deletion", "Confirmer la suppression", "Confirmar eliminación"),
    /// Title of the dialog saving a workspace.
    SaveWorkspaceTitle => (
        "Save as a workspace",
        "Enregistrer comme espace de travail",
        "Guardar como espacio de trabajo"
    ),
    /// Title of the dialog renaming a workspace.
    RenameWorkspaceTitle => (
        "Rename the workspace",
        "Renommer l’espace de travail",
        "Renombrar el espacio de trabajo"
    ),
    /// Labels the name of a workspace.
    WorkspaceNameField => ("Name", "Nom", "Nombre"),
    /// Says what saving under a name already used does.
    WorkspaceReplaces => (
        "A workspace of the same name is replaced.",
        "Un espace de travail de même nom est remplacé.",
        "Se sustituye un espacio de trabajo del mismo nombre."
    ),
    /// Changes the chosen imported theme.
    EditTheme => ("Edit…", "Modifier…", "Editar…"),
    /// Changes a copy of the chosen shipped theme.
    CustomiseTheme => ("Customise…", "Personnaliser…", "Personalizar…"),
    /// Title of the form of an imported theme.
    EditThemeTitle => ("Edit theme", "Modifier le thème", "Editar tema"),
    /// Title of the form of a copy of a shipped theme.
    CustomiseThemeTitle => ("Customise theme", "Personnaliser le thème", "Personalizar tema"),
    /// Says what customising a shipped theme does.
    ShippedThemeStays => (
        "A shipped theme stays as it is: this makes a new one, under the name below.",
        "Un thème fourni reste tel quel : ceci en crée un nouveau, sous le nom ci-dessous.",
        "Un tema incluido no cambia: esto crea uno nuevo, con el nombre de abajo."
    ),
    /// Labels the text of a theme.
    ForegroundColour => ("Text", "Texte", "Texto"),
    /// Labels the background of a theme.
    BackgroundColour => ("Background", "Fond", "Fondo"),
    /// Labels the cursor of a theme.
    CursorColour => ("Cursor", "Curseur", "Cursor"),
    /// Labels the selection of a theme.
    SelectionColour => ("Selection", "Sélection", "Selección"),
    /// Says what the colour of the text is for.
    ForegroundHint => (
        "Everything printed without a colour of its own: most of what you read.",
        "Tout ce qui s'affiche sans couleur propre : l'essentiel de ce que vous lisez.",
        "Todo lo que se muestra sin color propio: casi todo lo que lee."
    ),
    /// Says what the colour of the background is for.
    BackgroundHint => (
        "The background of the terminal.",
        "Le fond du terminal.",
        "El fondo del terminal."
    ),
    /// Says what the colour of the cursor is for.
    CursorHint => (
        "The block or bar where you type.",
        "Le bloc ou la barre où vous tapez.",
        "El bloque o la barra donde escribe."
    ),
    /// Names the opacity of a theme.
    OpacityField => (
        "Opacity (%)",
        "Opacité (%)",
        "Opacidad (%)"
    ),
    /// Says what the opacity of a theme does.
    OpacityHint => (
        "100 is opaque. Less lets what is behind the window show through the background of the terminals (10 to 100).",
        "100 est opaque. Moins laisse voir ce qui est derrière la fenêtre à travers le fond des terminaux (10 à 100).",
        "100 es opaco. Menos deja ver lo que hay detrás de la ventana a través del fondo de los terminales (10 a 100)."
    ),
    /// Says what the colour of the selection is for.
    SelectionHint => (
        "The background of the text you select with the mouse.",
        "Le fond du texte sélectionné à la souris.",
        "El fondo del texto seleccionado con el ratón."
    ),
    /// Starts or stops synchronized input.
    ToggleSync => (
        "Synchronize input",
        "Saisie synchronisée",
        "Entrada sincronizada"
    ),
    /// Takes the focused pane in or out of synchronized input.
    TogglePane => (
        "Add or remove this pane from synchronized input",
        "Ajouter ou retirer ce panneau de la saisie synchronisée",
        "Añadir o quitar este panel de la entrada sincronizada"
    ),
    /// Takes the focused pane out of synchronized input, from its menu.
    LeavePaneOut => (
        "Remove this pane from synchronized input",
        "Retirer ce panneau de la saisie synchronisée",
        "Quitar este panel de la entrada sincronizada"
    ),
    /// Takes the focused pane back into synchronized input, from its menu.
    TakePaneIn => (
        "Add this pane to synchronized input",
        "Ajouter ce panneau à la saisie synchronisée",
        "Añadir este panel a la entrada sincronizada"
    ),
    /// Stops synchronized input, from a menu or the bar.
    StopSyncCommand => (
        "Stop synchronized input",
        "Arrêter la saisie synchronisée",
        "Detener la entrada sincronizada"
    ),
    /// The button of the bar that starts and stops synchronized input.
    SyncPill => ("Sync input", "Saisie sync.", "Entrada sinc."),
    /// Said in a pane when the panes cannot be evened out.
    NoRoomToBalance => (
        "The window is too small to even out the panes.",
        "La fenêtre est trop petite pour égaliser les panneaux.",
        "La ventana es demasiado pequeña para igualar los paneles."
    ),
    /// Asks for the summary of the machine of a session now.
    MachineSummary => ("Machine summary", "Résumé de la machine", "Resumen del equipo"),
    /// Said when a server gave no summary of its machine.
    NoSummary => (
        "The server gave no summary of its machine.",
        "Le serveur n’a pas donné de résumé de sa machine.",
        "El servidor no ha dado un resumen de su equipo."
    ),
    /// Whether the kept password is offered at the prompts of sudo and su.
    FillLabel => (
        "Offer the kept password at sudo and su",
        "Proposer le mot de passe gardé à sudo et su",
        "Ofrecer la contraseña guardada en sudo y su"
    ),
    /// Whether a session joins a tmux session kept on the server.
    ResumeLabel => (
        "Resume in tmux on the server",
        "Reprendre dans tmux sur le serveur",
        "Retomar en tmux en el servidor"
    ),
    /// Said over a session joining a tmux session another client is attached to.
    TmuxShared => (
        "Another client is attached to this tmux session: what is typed and shown is shared, and the screen takes the size of the smallest.",
        "Un autre client est attaché à cette session tmux : ce qui est tapé et affiché est partagé, et l’écran prend la taille du plus petit.",
        "Otro cliente está conectado a esta sesión de tmux: lo que se escribe y se muestra se comparte, y la pantalla toma el tamaño del menor."
    ),
    /// What a session records of its output, in a file.
    RecordLabel => (
        "Record the session in a file",
        "Enregistrer la session dans un fichier",
        "Grabar la sesión en un archivo"
    ),
    /// The menu item that synchronises the files with other computers.
    SynchroniseMenu => (
        "Synchronize Configuration…",
        "Synchroniser la configuration…",
        "Sincronizar la configuración…"
    ),
    /// The title of the synchronisation.
    SyncTitle => (
        "Synchronize configuration",
        "Synchroniser la configuration",
        "Sincronizar la configuración"
    ),
    /// What the synchronisation does, before its fields.
    SyncExplanation => (
        "Inventory, snippets, settings and the Kerberos configuration are sealed by the passphrase and put in a folder your other computers read. Nothing is merged. Tickets never leave.",
        "Inventaire, snippets, réglages et configuration Kerberos sont chiffrés par la phrase secrète et déposés dans un dossier que lisent vos autres ordinateurs. Rien n’est fusionné. Les tickets ne partent jamais.",
        "Inventario, snippets, ajustes y configuración de Kerberos se cifran con la frase secreta y se dejan en una carpeta que leen sus otros equipos. No se fusiona nada. Los tickets nunca salen."
    ),
    /// The shared folder.
    SyncFolderField => (
        "Shared folder",
        "Dossier partagé",
        "Carpeta compartida"
    ),
    /// Which folder to choose, under its field.
    SyncFolderHint => (
        "For example a new “SGKterm” folder in iCloud Drive or Google Drive, which copies it to your computers.",
        "Par exemple un nouveau dossier « SGKterm » dans iCloud Drive ou Google Drive, qui le recopie sur vos ordinateurs.",
        "Por ejemplo una carpeta nueva «SGKterm» en iCloud Drive o Google Drive, que la copia a sus equipos."
    ),
    /// Opens the window choosing a folder.
    ChooseFolder => ("Choose…", "Choisir…", "Elegir…"),
    /// The passphrase of the shared folder.
    SyncPassphraseField => (
        "Passphrase of the folder (8 characters at least)",
        "Phrase secrète du dossier (8 caractères au moins)",
        "Frase secreta de la carpeta (8 caracteres como mínimo)"
    ),
    /// The passphrase again, for the first time only.
    SyncConfirmField => (
        "Passphrase again (first time only)",
        "Phrase secrète encore (la première fois seulement)",
        "Frase secreta otra vez (solo la primera vez)"
    ),
    /// Whether the vault travels too.
    SyncVaultToggle => (
        "Synchronize the vault too (it stays sealed)",
        "Synchroniser aussi le coffre (il reste chiffré)",
        "Sincronizar también el cofre (sigue cifrado)"
    ),
    /// Whether to go on without asking.
    SyncAutomaticToggle => (
        "Synchronize automatically (key kept here)",
        "Synchroniser automatiquement (clé gardée ici)",
        "Sincronizar automáticamente (clave guardada aquí)"
    ),
    /// Whether the folder is written again, which changes its passphrase.
    SyncReplaceToggle => (
        "Replace the folder with the files from here",
        "Remplacer le dossier par les fichiers d’ici",
        "Sustituir la carpeta por los archivos de aquí"
    ),
    /// Said when the synchronisation goes on by itself.
    SyncOn => (
        "Automatic synchronization is on.",
        "La synchronisation automatique est active.",
        "La sincronización automática está activada."
    ),
    /// The vault travels.
    SyncVaultIn => (
        "The vault is synchronized too.",
        "Le coffre est synchronisé aussi.",
        "El cofre también se sincroniza."
    ),
    /// The vault stays.
    SyncVaultOut => (
        "The vault is not synchronized.",
        "Le coffre n’est pas synchronisé.",
        "El cofre no se sincroniza."
    ),
    /// Synchronises at once.
    SyncNow => ("Synchronize now", "Synchroniser maintenant", "Sincronizar ahora"),
    /// Opens the form of a synchronisation that goes on by itself.
    SyncChange => ("Change…", "Modifier…", "Cambiar…"),
    /// Stops synchronising by itself.
    SyncTurnOff => ("Turn off", "Désactiver", "Desactivar"),
    /// What arrived while the application runs.
    SyncArrivedExplanation => (
        "Another computer changed these files. SGKterm takes them when it restarts.",
        "Un autre ordinateur a modifié ces fichiers. SGKterm les prendra à son redémarrage.",
        "Otro equipo ha modificado estos archivos. SGKterm los tomará al reiniciarse."
    ),
    /// The passphrase was changed elsewhere.
    SyncPassphraseChanged => (
        "The passphrase of the shared folder was changed on another computer. Open “Synchronize Configuration…”, then “Change…”, and type the new one.",
        "La phrase secrète du dossier partagé a été changée sur un autre ordinateur. Ouvrez « Synchroniser la configuration… », puis « Modifier… », et tapez la nouvelle.",
        "La frase secreta de la carpeta compartida se cambió en otro equipo. Abra «Sincronizar la configuración…», luego «Cambiar…», y escriba la nueva."
    ),
    /// The system could not open its window choosing files.
    FileWindowMissing => (
        "No window to choose files",
        "Pas de fenêtre pour choisir des fichiers",
        "No hay ventana para elegir archivos"
    ),
    /// What to do about it.
    FileWindowMissingHelp => (
        "Install xdg-desktop-portal and\nthe portal of your desktop\n(xdg-desktop-portal-gtk, -gnome\nor -kde), then log in again.",
        "Installez xdg-desktop-portal et\nle portail de votre bureau\n(xdg-desktop-portal-gtk, -gnome\nou -kde), puis reconnectez-vous.",
        "Instale xdg-desktop-portal y el\nportal de su escritorio\n(xdg-desktop-portal-gtk, -gnome\no -kde) y vuelva a entrar."
    ),
    /// Starts the synchronisation.
    SyncButton => ("Synchronize", "Synchroniser", "Sincronizar"),
    /// The title of the question about files changed on both sides.
    SyncConflictTitle => (
        "Files changed on both sides",
        "Fichiers modifiés des deux côtés",
        "Archivos modificados en ambos lados"
    ),
    /// What the conflicts are.
    SyncConflictExplanation => (
        "These files changed here and in the folder since they were alike. The one you do not choose is kept beside the other.",
        "Ces fichiers ont changé ici et dans le dossier depuis qu’ils étaient identiques. Celui que vous ne choisissez pas est gardé à côté de l’autre.",
        "Estos archivos cambiaron aquí y en la carpeta desde que eran iguales. El que no elija se guarda junto al otro."
    ),
    /// Keeps the files of this computer.
    SyncKeepMine => ("Keep mine", "Garder les miens", "Conservar los míos"),
    /// Takes the files of the folder.
    SyncTakeTheirs => ("Take the folder’s", "Prendre ceux du dossier", "Tomar los de la carpeta"),
    /// The title of what a synchronisation did.
    SyncReportTitle => (
        "Synchronization done",
        "Synchronisation faite",
        "Sincronización hecha"
    ),
    /// Restarts to use the files received.
    SyncRestart => ("Restart now", "Redémarrer maintenant", "Reiniciar ahora"),
    /// Restarts later.
    SyncLater => ("Later", "Plus tard", "Más tarde"),
    /// Why a restart is offered.
    SyncRestartExplained => (
        "Files were received: SGKterm uses them once restarted. Until then, do not change servers or snippets, which would overwrite them.",
        "Des fichiers ont été reçus : SGKterm les utilise une fois relancé. D’ici là, ne modifiez ni serveurs ni snippets, ce qui les écraserait.",
        "Se han recibido archivos: SGKterm los usa al reiniciarse. Hasta entonces no cambie servidores ni snippets, porque los sobrescribiría."
    ),
    /// The field holding the command run on several servers.
    GroupCommandField => ("Command (one line)", "Commande (une ligne)", "Comando (una línea)"),
    /// Starts the run.
    GroupRunButton => ("Run", "Exécuter", "Ejecutar"),
    /// Asked before a command runs on sensitive servers.
    GroupConfirmTitle => (
        "Run it on these sensitive servers too?",
        "L’exécuter aussi sur ces serveurs sensibles ?",
        "¿Ejecutarlo también en estos servidores sensibles?"
    ),
    /// Said of a server that asked something while a command ran on several.
    GroupAsked => (
        "The server asks a question (key, password…): open it once by hand, then run again.",
        "Le serveur pose une question (clé, mot de passe…) : ouvrez-le une fois à la main, puis relancez.",
        "El servidor hace una pregunta (clave, contraseña…): ábralo una vez a mano y vuelva a ejecutar."
    ),
    /// Stops the servers still running.
    GroupStopButton => ("Stop", "Arrêter", "Detener"),
    /// Copies what the servers wrote.
    GroupCopyButton => ("Copy the results", "Copier les résultats", "Copiar los resultados"),
    /// The command was refused: nothing written.
    GroupNoCommand => (
        "Write the command to run.",
        "Écrivez la commande à exécuter.",
        "Escriba el comando que ejecutar."
    ),
    /// The command was refused: more than one line, or control characters.
    GroupBadCommand => (
        "The command must be one line of text, without control characters.",
        "La commande doit tenir sur une ligne de texte, sans caractère de contrôle.",
        "El comando debe ser una línea de texto, sin caracteres de control."
    ),
    /// The button giving the kept password to the prompt that asks for it.
    FillButton => ("Fill", "Remplir", "Rellenar"),
    /// Names the part of a form that keeps a password.
    KeptPasswordTitle => ("Kept password", "Mot de passe gardé", "Contraseña guardada"),
    /// The vault is not open.
    KeptUnknown => ("The vault is closed: it cannot say whether one is kept.", "Coffre fermé : impossible de dire si un mot de passe est gardé.", "Cofre cerrado: no se sabe si hay una contraseña guardada."),
    /// What follows was noted when the vault was last open.
    AsLastOpened => ("This is as of the last opening of the vault.", "D’après la dernière ouverture du coffre.", "Dato de la última apertura del cofre."),
    /// Opens the vault from a form.
    OpenVaultNow => ("Open the vault", "Ouvrir le coffre", "Abrir el cofre"),
    /// Shown in the empty field of a password already kept.
    KeptPlaceholder => ("Saved. Type to replace it.", "Enregistré. Saisir pour le remplacer.", "Guardada. Escriba para cambiarla."),
    /// Forgets the password kept.
    ForgetKept => ("Erase", "Effacer", "Borrar"),
    /// Said of a password marked to be erased.
    ErasedOnSave => ("It will be erased on saving.", "Il sera effacé à l’enregistrement.", "Se borrará al guardar."),
    /// Takes back the erasing of a password.
    KeepAfterAll => ("Do not erase", "Ne pas effacer", "No borrar"),
    /// Shown in the empty search of the vault.
    VaultSearch => ("Search account, server or folder", "Chercher compte, serveur ou dossier", "Buscar cuenta, servidor o carpeta"),
    /// Heads the settings of the vault.
    VaultSettings => ("Settings", "Réglages", "Ajustes"),
    /// Whether Touch ID opens the vault.
    TouchIdOpens => ("Open with Touch ID", "Ouvrir avec Touch ID", "Abrir con Touch ID"),
    /// Said when a search finds nothing.
    VaultNothingFound => ("Nothing found.", "Rien trouvé.", "No se encontró nada."),
    /// The name of a variable.
    VariableName => ("Name", "Nom", "Nombre"),
    /// The value of a variable.
    VariableValue => ("Value", "Valeur", "Valor"),
    /// Adds a line to the variables.
    AddVariable => ("+ Add a variable", "+ Ajouter une variable", "+ Añadir variable"),
    /// Adds a command.
    AddCommand => ("+ Add a command", "+ Ajouter une commande", "+ Añadir comando"),
    /// Takes no variable.
    NoVariables => ("No variables, not even those from above", "Aucune variable, même celles du dessus", "Ninguna variable, tampoco las de arriba"),
    /// Runs no command.
    NoCommands => ("No commands, not even those from above", "Aucune commande, même celles du dessus", "Ningún comando, tampoco los de arriba"),
    /// Names the variables of a session.
    EnvLabel => ("Variables", "Variables", "Variables"),
    /// What the vault list says of a password of the inventory.
    SharedKind => ("Password of the inventory", "Mot de passe de l’inventaire", "Contraseña del inventario"),
    /// Names a password kept for a folder or a server.
    SharedPasswordLabel => ("Password", "Mot de passe", "Contraseña"),
    /// What keeping that password means.
    SharedPasswordHint => (
        "Kept in the vault for the account above, and sent only when connecting as it. Empty changes nothing.",
        "Gardé dans le coffre pour le compte ci-dessus, et envoyé seulement quand on se connecte avec lui. Vide : rien ne change.",
        "Se guarda en el cofre para la cuenta de arriba y solo se envía al conectar con ella. Vacío: no cambia nada."
    ),
    /// Names the commands typed on opening.
    ScriptLabel => ("Commands on opening", "Commandes à l’ouverture", "Comandos al abrir"),
    /// The proxy a session goes through.
    ProxyLabel => (
        "Proxy (socks5:// or http://, \"none\" cuts the one above)",
        "Proxy (socks5:// ou http://, « none » coupe celui du dessus)",
        "Proxy (socks5:// o http://, \"none\" corta el de arriba)"
    ),
    /// Asks for the summary of the machine once connected.
    SummaryLabel => (
        "Summary on connecting",
        "Résumé à la connexion",
        "Resumen al conectar"
    ),
    /// What reading that summary leaves on the server.
    SummaryLogged => (
        "The server may log the command that reads it.",
        "Le serveur peut journaliser la commande qui le lit.",
        "El servidor puede registrar el comando que lo lee."
    ),
    /// Gives every pane of the tab as much room as the others.
    BalancePanes => (
        "Even out the panes",
        "Égaliser les panneaux",
        "Igualar los paneles"
    ),
    /// Starts synchronized input, from a question.
    StartSync => ("Synchronize", "Synchroniser", "Sincronizar"),
    /// Stops synchronized input, from its banner.
    StopSync => ("Stop", "Arrêter", "Detener"),
    /// Asks which sensitive servers take part.
    SensitiveTitle => (
        "Sensitive servers",
        "Serveurs sensibles",
        "Servidores sensibles"
    ),
    /// Says what ticking a sensitive server does.
    SensitiveExplanation => (
        "What you type, passwords included, will go to every participating pane. Tick the sensitive servers that take part; the others are left out.",
        "Ce que vous tapez, mots de passe compris, ira à tous les panneaux participants. Cochez les serveurs sensibles qui y prennent part ; les autres restent exclus.",
        "Lo que escriba, contraseñas incluidas, irá a todos los paneles participantes. Marque los servidores sensibles que participan; los demás quedan fuera."
    ),
    /// Asks before a paste of several lines runs unread.
    PasteTitle => ("Paste several lines?", "Coller plusieurs lignes ?", "¿Pegar varias líneas?"),
    /// Said when a program changed the clipboard.
    ClipboardWritten => ("A program wrote to the clipboard", "Un programme a écrit dans le presse-papiers", "Un programa escribió en el portapapeles"),
    /// Asks before sending several lines to several panes.
    SyncPasteTitle => (
        "Send several lines?",
        "Envoyer plusieurs lignes ?",
        "¿Enviar varias líneas?"
    ),
    /// Sends what was asked about.
    SendButton => ("Send", "Envoyer", "Enviar"),
    /// Marks a pane taking part in synchronized input.
    Participating => ("synchronized", "synchronisé", "sincronizado"),
    /// Marks a pane left out of synchronized input.
    LeftOut => ("left out", "exclu", "excluido"),
    /// Synchronized input needs two panes able to receive it.
    SyncNeedsPanes => (
        "Synchronized input needs two panes ready to receive it.",
        "La saisie synchronisée demande au moins deux panneaux prêts.",
        "La entrada sincronizada necesita dos paneles listos."
    ),
    /// A pane cannot take part for now.
    PaneNotReady => (
        "This pane cannot take part until its session is open and asks nothing.",
        "Ce panneau ne peut pas participer tant que sa session n’est pas ouverte ou qu’elle pose une question.",
        "Este panel no puede participar hasta que su sesión esté abierta y no pregunte nada."
    ),
    /// Puts and takes off tags.
    TagsButton => ("Tags", "Tags", "Etiquetas"),
    /// Marks every server listed.
    SelectAll => ("Select all", "Tout sélectionner", "Seleccionar todo"),
    /// Takes the selection back, once everything is selected.
    SelectNone => ("Deselect all", "Tout désélectionner", "Deseleccionar todo"),
    /// Saves a search.
    SaveView => ("Save the view", "Enregistrer la vue", "Guardar la vista"),
    /// Removes a view.
    DeleteView => ("Delete the view", "Supprimer la vue", "Eliminar la vista"),
    /// The filing rules.
    RulesButton => ("Filing rules", "Règles de classement", "Reglas de clasificación"),
    /// What the rules do.
    RulesExplanation => (
        "A discovered server goes, on arrival, into the folder of the first rule that fits it. Saving a rule also files the unsorted servers it fits.",
        "À son arrivée, un serveur découvert va dans le dossier de la première règle qui lui convient. Enregistrer une règle range aussi les serveurs à classer qu’elle vise.",
        "Al llegar, un servidor descubierto va a la carpeta de la primera regla que le corresponda. Guardar una regla clasifica además los servidores pendientes a los que corresponda."
    ),
    /// The identities of the organisation, and their window.
    IdentitiesButton => ("Identities", "Identités", "Identidades"),
    /// What identities are.
    IdentitiesExplanation => (
        "An identity is a way of signing in: account, methods, key. A server opens with its default one, or with the one you choose. Passwords stay in the vault.",
        "Une identité est une façon de se connecter : compte, méthodes, clé. Un serveur s’ouvre avec la sienne par défaut, ou celle que vous choisissez. Les mots de passe restent dans le coffre.",
        "Una identidad es una forma de acceder: cuenta, métodos, clave. Un servidor se abre con la suya por defecto, o con la que elija. Las contraseñas siguen en la caja fuerte."
    ),
    /// Nothing defined yet.
    NoIdentitiesYet => (
        "No identity yet.",
        "Aucune identité pour l’instant.",
        "Todavía no hay identidades."
    ),
    /// Makes an identity.
    AddIdentity => ("Add an identity", "Ajouter une identité", "Añadir una identidad"),
    /// Makes an identity from the form of a server or of a folder.
    NewIdentityButton => ("New identity…", "Nouvelle identité…", "Nueva identidad…"),
    /// What keeping the password of an identity means.
    IdentityPasswordHint => (
        "Kept in the vault for the account above, and sent to every server opened with this identity. Empty changes nothing.",
        "Gardé dans le coffre pour le compte ci-dessus, et envoyé à tout serveur ouvert avec cette identité. Vide : rien ne change.",
        "Se guarda en el cofre para la cuenta de arriba y se envía a todo servidor abierto con esta identidad. Vacío: no cambia nada."
    ),
    /// Changes an identity.
    EditIdentity => ("Edit the identity", "Modifier l’identité", "Editar la identidad"),
    /// Asks before deleting identities.
    DeleteIdentities => (
        "Delete these identities? Servers that name them open with their usual settings.",
        "Supprimer ces identités ? Les serveurs qui les nomment s’ouvrent avec leurs réglages habituels.",
        "¿Eliminar estas identidades? Los servidores que las nombran se abren con sus ajustes habituales."
    ),
    /// Opens a server with an identity of its own choosing.
    OpenAsButton => ("Connect with…", "Connecter avec…", "Conectar con…"),
    /// The choice of opening with no identity: the settings as they are.
    UsualSettings => ("Usual settings", "Réglages habituels", "Ajustes habituales"),
    /// Said of the list of the identities seen from a server or a folder.
    IdentitiesSeenHint => (
        "Only what is available here. An identity is changed from the folder that defines it.",
        "Seulement ce qui est disponible ici. Une identité se modifie depuis le dossier qui la définit.",
        "Solo lo disponible aquí. Una identidad se cambia desde la carpeta que la define."
    ),
    /// An identity, to choose one.
    IdentityLabel => ("Identity", "Identité", "Identidad"),
    /// The identity a server opens with by default.
    DefaultIdentityLabel => ("Default identity", "Identité par défaut", "Identidad por defecto"),
    /// Said before the name of a server that keeps an identity for itself.
    ServerScope => ("Server", "Serveur", "Servidor"),
    /// The server being made, in the places an identity can be defined for.
    NewServerScope => ("This new server", "Ce nouveau serveur", "Este servidor nuevo"),
    /// The folder being made, in the places an identity can be defined for.
    NewFolderScope => ("This new folder", "Ce nouveau dossier", "Esta carpeta nueva"),
    /// Where an identity is defined.
    DefinedForLabel => ("Defined for", "Définie pour", "Definida para"),
    /// An identity for everything.
    WholeOrganisation => (
        "The whole organisation",
        "Toute l’organisation",
        "Toda la organización"
    ),
    /// An identity that is never the default.
    SingleUseLabel => ("Single use", "Usage unique", "Un solo uso"),
    /// What single use means.
    SingleUseHint => (
        "Never opened by default: only when you choose it.",
        "Jamais ouverte par défaut : seulement quand vous la choisissez.",
        "Nunca se abre por defecto: solo cuando la elige."
    ),
    /// The rules giving tags.
    TagRulesButton => ("Tag rules", "Règles de tags", "Reglas de etiquetas"),
    /// What they do.
    TagRulesExplanation => (
        "A server has the tags of every rule that fits it, for as long as it does.",
        "Un serveur porte les tags de toutes les règles qui lui conviennent, tant qu’elles lui conviennent.",
        "Un servidor lleva las etiquetas de todas las reglas que le correspondan, mientras le correspondan."
    ),
    /// What a rule giving tags looks at.
    TagRuleKind => ("Servers to tag", "Serveurs à taguer", "Servidores a etiquetar"),
    /// How the groups of such a rule combine.
    TagGroupsHint => (
        "A server in any one of the ticked groups is tagged.",
        "Un serveur de l’un des groupes cochés reçoit les tags.",
        "Se etiqueta un servidor que esté en cualquiera de los grupos marcados."
    ),
    /// Asks before removing rules giving tags.
    DeleteTagRules => (
        "Delete these rules? The tags they give go with them.",
        "Supprimer ces règles ? Les tags qu’elles donnent disparaissent avec elles.",
        "¿Eliminar estas reglas? Las etiquetas que dan desaparecen con ellas."
    ),
    /// The tags rules give a server.
    RuleTagsKept => (
        "Given by tag rules (change them there)",
        "Donnés par les règles de tags (à modifier dans les règles)",
        "Dadas por las reglas de etiquetas (se cambian en las reglas)"
    ),
    /// Where a tag comes from.
    TagOfServer => ("Written on the server", "Défini sur le serveur", "Definida en el servidor"),
    /// A tag of a folder.
    TagOfFolder => ("Given by a folder", "Donné par un dossier", "Dada por una carpeta"),
    /// A tag of a rule.
    TagOfRule => ("Given by a tag rule", "Donné par une règle de tags", "Dada por una regla de etiquetas"),
    /// A group shown as a tag.
    TagOfGroup => ("Directory group", "Groupe de l’annuaire", "Grupo del directorio"),
    /// The first page of a form.
    PageGeneral => ("General", "Général", "General"),
    /// The page of where to connect.
    PageConnection => ("Connection", "Connexion", "Conexión"),
    /// The page of how to sign in.
    PageAccess => ("Access", "Accès", "Acceso"),
    /// The page of what a session does.
    PageSession => ("Session", "Session", "Sesión"),
    /// Gives a setting up so that it is inherited.
    InheritAgain => ("Inherit", "Hériter", "Heredar"),
    /// Why there is no rule to add.
    RuleNeedsFolder => (
        "Make a folder first: a rule files into one.",
        "Créez d’abord un dossier : une règle y range.",
        "Cree primero una carpeta: una regla clasifica en ella."
    ),
    /// No rule exists.
    NoRulesYet => ("No rule yet.", "Aucune règle pour l’instant.", "Todavía no hay reglas."),
    /// Adds a filing rule.
    AddRule => ("Add a rule", "Ajouter une règle", "Añadir una regla"),
    /// Tries a rule earlier.
    RaiseRule => ("Raise", "Monter", "Subir"),
    /// Files what waits.
    FileNow => (
        "File unsorted servers",
        "Classer les serveurs en attente",
        "Clasificar los pendientes"
    ),
    /// The tags of a server.
    TagsLabel => ("Tags", "Tags", "Etiquetas"),
    /// The tags the folders of a server give it.
    FolderTags => (
        "Given by its folders (change them there)",
        "Donnés par les dossiers (à modifier sur le dossier)",
        "Dadas por las carpetas (se cambian en la carpeta)"
    ),
    /// The tags a folder receives from those above.
    FolderTagsAbove => (
        "Given by the folders above",
        "Donnés par les dossiers parents",
        "Dadas por las carpetas superiores"
    ),
    /// How a tag is added.
    TagsPlaceholder => ("Type a tag, then Return", "Écrire un tag, puis Entrée", "Escriba una etiqueta y pulse Intro"),
    /// The groups of the directory, as tags.
    GroupsKept => ("Directory groups (read only)", "Groupes de l’annuaire (lecture seule)", "Grupos del directorio (solo lectura)"),
    /// What a rule looks at.
    RuleKind => ("Servers to file", "Serveurs à classer", "Servidores a clasificar"),
    /// A group of the directory.
    HostGroup => ("Those of a directory group", "Ceux d’un groupe de l’annuaire", "Los de un grupo del directorio"),
    /// A pattern of names.
    NamePattern => ("Those whose name matches a pattern", "Ceux dont le nom suit un motif", "Aquellos cuyo nombre sigue un patrón"),
    /// The group of a rule.
    GroupLabel => ("Host group", "Groupe de serveurs", "Grupo de servidores"),
    /// The groups of a rule.
    GroupsLabel => ("Host groups", "Groupes de serveurs", "Grupos de servidores"),
    /// No group of a rule is chosen.
    NoGroupChosen => ("Choose one or more…", "Choisir un ou plusieurs…", "Elija uno o varios…"),
    /// How the groups of a rule combine.
    GroupsHint => (
        "A server in any one of the ticked groups is filed.",
        "Un serveur de l’un des groupes cochés est classé.",
        "Se clasifica un servidor que esté en cualquiera de los grupos marcados."
    ),
    /// The pattern of a rule.
    PatternLabel => ("Name pattern", "Motif de nom", "Patrón de nombre"),
    /// How a pattern is written.
    PatternHint => ("* stands for any text, ? for one character: web* matches every name starting with web.", "* remplace n’importe quel texte, ? un seul caractère : web* vise les noms qui commencent par web.", "* sustituye cualquier texto y ? un solo carácter: web* abarca los nombres que empiezan por web."),
    /// Where a rule files.
    RuleFolder => ("File into", "Les ranger dans", "Clasificarlos en"),
    /// The title of a changed rule.
    EditRule => ("Edit the rule", "Modifier la règle", "Editar la regla"),
    /// Asks before removing filing rules.
    DeleteRules => (
        "Delete these rules? What they filed stays.",
        "Supprimer ces règles ? Ce qu’elles ont classé reste.",
        "¿Eliminar estas reglas? Lo que clasificaron se queda."
    ),
    /// Files the servers again as rules say.
    ReapplyRules => (
        "Re-apply…",
        "Ré-appliquer…",
        "Volver a aplicar…"
    ),
    /// Asks whether the servers are to be filed again.
    ReapplyTitle => (
        "Re-apply the rules?",
        "Ré-appliquer les règles ?",
        "¿Volver a aplicar las reglas?"
    ),
    /// Asks whether filed servers are to move.
    MoveFiledTitle => (
        "Move filed servers?",
        "Déplacer des serveurs déjà rangés ?",
        "¿Mover servidores ya clasificados?"
    ),
    /// Moves them.
    MoveFiledButton => ("Move them", "Les déplacer", "Moverlos"),
    /// Leaves them where they are.
    LeaveFiled => ("Leave them there", "Les laisser", "Dejarlos"),
    /// Tries a rule later.
    LowerRule => ("Lower", "Descendre", "Bajar"),
    /// The order of a rule.
    ColumnRank => ("#", "N°", "N.º"),
    /// What a rule looks at, in the list.
    ColumnMatch => ("Match by", "Choisir par", "Elegir por"),
    /// The group or pattern of a rule, in the list.
    ColumnValue => ("Group or pattern", "Groupe ou motif", "Grupo o patrón"),
    /// How many servers a rule matches.
    ColumnServers => ("Servers", "Serveurs", "Servidores"),
    /// The duplicates found.
    Duplicates => ("Duplicates", "Doublons", "Duplicados"),
    /// The title of a proposed merge.
    MergeTitle => ("Same server?", "Même serveur ?", "¿El mismo servidor?"),
    /// What a merge keeps.
    MergeKeeps => (
        "Merged, the discovered server takes the folder, tags and settings of yours, and answers to its name.",
        "Fusionné, le serveur découvert prend le dossier, les tags et les réglages du vôtre, et répond aussi à son nom.",
        "Al fusionar, el servidor descubierto toma la carpeta, las etiquetas y los ajustes del suyo, y responde también a su nombre."
    ),
    /// What a merge changes of server keys.
    MergeKeys => (
        "Only the server keys of the directory will then be trusted.",
        "Seules les clés de serveur de l’annuaire feront alors foi.",
        "A partir de entonces solo valdrán las claves de servidor del directorio."
    ),
    /// Merges two servers.
    MergeButton => ("Merge", "Fusionner", "Fusionar"),
    /// Keeps two servers apart.
    KeepApart => ("Keep apart", "Garder séparés", "Mantener separados"),
    /// Decides later.
    Later => ("Later", "Plus tard", "Más tarde"),
    /// Imports servers from a file.
    ImportButton => ("Import…", "Importer…", "Importar…"),
    /// Brings a file in or writes one.
    ExchangeButton => ("Import/Export…", "Importer/Exporter…", "Importar/Exportar…"),
    /// The title of that question.
    ExchangeTitle => ("Import or export", "Importer ou exporter", "Importar o exportar"),
    /// What it offers.
    ExchangeBody => (
        "Bring servers in from a file, or write the inventory and snippets to one.",
        "Faire entrer des serveurs depuis un fichier, ou écrire l’inventaire et les snippets dans un fichier.",
        "Traer servidores desde un archivo, o escribir el inventario y los fragmentos en uno."
    ),
    /// Writes a file.
    ExportButton => ("Export…", "Exporter…", "Exportar…"),
    /// The title of what is written.
    ExportTitle => ("Export", "Export", "Exportación"),
    /// What a file written never holds.
    ExportNoSecrets => (
        "Passwords and keys are never written. Commands, variables and snippets are written as they are.",
        "Les mots de passe et les clés ne sont jamais écrits. Les commandes, variables et snippets le sont tels quels.",
        "Las contraseñas y las claves nunca se escriben. Los comandos, variables y fragmentos se escriben tal cual."
    ),
    /// Over the folders.
    ExchangeFolders => ("Folders", "Dossiers", "Carpetas"),
    /// Ticks or unticks all.
    ExchangeAll => ("All", "Tout", "Todo"),
    /// What is in no folder.
    ExchangeNoFolder => ("No folder", "Sans dossier", "Sin carpeta"),
    /// Over what goes.
    ExchangeWhat => ("What goes", "Contenu", "Qué incluir"),
    /// The servers added by hand.
    ExchangeManual => ("Servers added by hand", "Serveurs ajoutés à la main", "Servidores añadidos a mano"),
    /// The servers of the directory.
    ExchangeDirectory => ("Servers of the directory", "Serveurs de l’annuaire", "Servidores del directorio"),
    /// The settings.
    ExchangeSettings => ("Settings of folders and servers", "Réglages des dossiers et serveurs", "Ajustes de carpetas y servidores"),
    /// What the accounts of an export are.
    ExchangeAccountsHint => (
        "Account names written in jump hosts and proxies; never a key or a password.",
        "Noms de compte écrits dans les rebonds et les proxys ; jamais une clé ni un mot de passe.",
        "Nombres de cuenta escritos en los saltos y los proxis; nunca una clave ni una contraseña."
    ),
    /// What commands and variables are.
    ExchangeCommandsHint => (
        "What is run when a session opens. A secret written there goes in clear.",
        "Ce qui est lancé à l’ouverture d’une session. Un secret écrit là part en clair.",
        "Lo que se ejecuta al abrir una sesión. Un secreto escrito ahí sale en claro."
    ),
    /// What saved views are.
    ExchangeViewsHint => (
        "The searches you saved in the inventory.",
        "Les recherches enregistrées dans l’inventaire.",
        "Las búsquedas que ha guardado en el inventario."
    ),
    /// Accounts of jump hosts and proxies.
    ExchangeAccounts => ("Accounts of jump hosts and proxies", "Comptes des rebonds et des proxys", "Cuentas de los saltos y los proxis"),
    /// Commands and variables.
    ExchangeCommands => ("Commands and variables", "Commandes et variables", "Comandos y variables"),
    /// The saved views.
    ExchangeViews => ("Saved views", "Vues enregistrées", "Vistas guardadas"),
    /// The tags of snippets.
    ExchangeSnippetTags => ("Tags of snippets", "Étiquettes des snippets", "Etiquetas de los fragmentos"),
    /// Where it goes.
    ExchangeInto => ("Put under", "Placer dans", "Colocar en"),
    /// Applies to the servers listed here.
    ExchangeApply => ("Apply to those I have too", "Appliquer à ceux que j’ai aussi", "Aplicar a los que yo también tengo"),
    /// Adds the missing ones.
    ExchangeAdd => ("And add the missing ones by hand", "Et ajouter à la main les manquants", "Y añadir a mano los que me faltan"),
    /// Leaves them aside.
    ExchangeIgnore => ("Leave aside", "Ignorer", "Ignorar"),
    /// What is done of what is there.
    ExchangeExisting => ("If already there", "Si existe déjà", "Si ya existe"),
    /// Keeps it.
    ExchangeKeep => ("Keep mine", "Garder le mien", "Conservar lo mío"),
    /// Replaces it.
    ExchangeReplace => ("Replace with the file", "Remplacer par le fichier", "Sustituir por el archivo"),
    /// Tags and settings.
    ExchangeTagsSettings => ("Tags and settings", "Étiquettes et réglages", "Etiquetas y ajustes"),
    /// Takes what is not trusted.
    ExchangeRisky => ("What runs or redirects, listed above", "Ce qui exécute ou redirige, listé ci-dessus", "Lo que ejecuta o redirige, listado arriba"),
    /// Says what a file would run or redirect.
    ExchangeRisks => (
        "This file sets what runs commands or changes the way to servers. It is not taken unless ticked.",
        "Ce fichier règle des choses qui exécutent des commandes ou changent le chemin vers les serveurs. Elles ne sont reprises que si la case est cochée.",
        "Este archivo define cosas que ejecutan comandos o cambian el camino a los servidores. Solo se toman si se marca la casilla."
    ),
    /// The title of an import.
    ImportTitle => ("Import", "Import", "Importación"),
    /// Confirms an import.
    ImportConfirm => ("Import", "Importer", "Importar"),
    /// What linked servers are.
    ImportLinked => (
        "This is your SSH configuration: its servers stay linked to it and are read there at each connection.",
        "C’est votre configuration SSH : ses serveurs y restent liés et y sont relus à chaque connexion.",
        "Es su configuración SSH: sus servidores quedan enlazados a ella y se leen allí en cada conexión."
    ),
    /// What the discovery settings are for.
    DirectoryExplanation => (
        "SGKterm reads the list of your servers in the directory of your realm, FreeIPA or Active Directory, with your ticket. Leave all as it is to have everything found and recognised.",
        "SGKterm lit la liste de vos serveurs dans l’annuaire de votre royaume, FreeIPA ou Active Directory, avec votre ticket. Laissez tout tel quel pour qu’il soit trouvé et reconnu seul.",
        "SGKterm lee la lista de sus servidores en el directorio de su dominio Kerberos, FreeIPA o Active Directory, con su ticket. Déjelo todo como está para que se encuentre y se reconozca solo."
    ),
    /// The inventory cannot be read or written.
    InventoryUnreadable => (
        "The inventory file is damaged: it is left untouched, and discovery is off.",
        "Le fichier d’inventaire est abîmé : il est laissé tel quel, et la découverte est arrêtée.",
        "El archivo del inventario está dañado: se deja intacto y el descubrimiento se detiene."
    ),
    /// Part of the directory could not be read.
    PartialReading => (
        "The directory could not be read entirely: nothing is removed.",
        "L’annuaire n’a pas pu être lu en entier : rien n’est retiré.",
        "El directorio no se pudo leer por completo: no se retira nada."
    ),
    /// Opens what waits for a ticket without one.
    WithoutTicket => (
        "Continue without ticket",
        "Continuer sans ticket",
        "Continuar sin ticket"
    ),
    /// Said by a pane whose ticket was not obtained.
    TicketNotObtained => (
        "Not connected: no Kerberos ticket.",
        "Connexion non lancée : pas de ticket Kerberos.",
        "Sin conectar: no hay ticket Kerberos."
    ),
    /// Said by a pane waiting for a ticket.
    WaitingForTicket => (
        "Waiting for a Kerberos ticket…",
        "En attente d’un ticket Kerberos…",
        "Esperando un ticket Kerberos…"
    ),
    /// Why commands cannot be gone through: the settings keep shells quiet.
    UnfollowedOff => (
        "Commands are not followed: the settings keep bash and zsh from signalling them.",
        "Les commandes ne sont pas suivies : les réglages empêchent bash et zsh de les signaler.",
        "No se siguen los comandos: los ajustes impiden que bash y zsh los señalen."
    ),
    /// Why commands cannot be gone through: not asked for servers.
    UnfollowedNotAsked => (
        "The commands of this server are not followed.",
        "Les commandes de ce serveur ne sont pas suivies.",
        "No se siguen los comandos de este servidor."
    ),
    /// Asked since the server was opened.
    UnfollowedNextConnection => (
        "The commands of this server will be followed from the next connection.",
        "Les commandes de ce serveur seront suivies à partir de la prochaine connexion.",
        "Los comandos de este servidor se seguirán a partir de la próxima conexión."
    ),
    /// `tmux` keeps the signals to itself.
    UnfollowedTmux => (
        "Commands cannot be followed within tmux.",
        "Les commandes ne peuvent pas être suivies avec tmux.",
        "No se pueden seguir los comandos dentro de tmux."
    ),
    /// The shell signals nothing.
    UnfollowedShell => (
        "This shell does not say where its commands are: bash 4.4 or later, or zsh, is needed, outside tmux.",
        "Ce shell ne dit pas où sont ses commandes : il faut bash 4.4 ou plus, ou zsh, hors de tmux.",
        "Este shell no dice dónde están sus comandos: hace falta bash 4.4 o posterior, o zsh, fuera de tmux."
    ),
    /// The directory cannot be read.
    DirectoryNeedsTicket => (
        "A valid ticket is needed to read the directory.",
        "Il faut un ticket valable pour lire l’annuaire.",
        "Se necesita un ticket válido para leer el directorio."
    ),
    /// The list cannot be brought up to date.
    ListKept => (
        "No valid ticket: this list is that of the last reading.",
        "Aucun ticket valable : cette liste est celle de la dernière lecture.",
        "Sin ticket válido: esta lista es la de la última lectura."
    ),
    /// Opens the ticket dialog.
    ShowTicket => ("Kerberos ticket…", "Ticket Kerberos…", "Ticket de Kerberos…"),
    /// The ticket button of the tab bar.
    TicketButton => ("Ticket", "Ticket", "Ticket"),
    /// Heads the cards of the servers on the home page.
    HomeServers => ("Servers", "Serveurs", "Servidores"),
    /// Heads the cards of the folders on the home page.
    HomeFolders => ("Folders", "Dossiers", "Carpetas"),
    /// Heads the cards of the destinations connected to lately.
    HomeRecent => ("Recent", "Récents", "Recientes"),
    /// Heads the cards of the workspaces.
    HomeWorkspaces => ("Workspaces", "Espaces de travail", "Espacios de trabajo"),
    /// Says what the search of the home page takes.
    HomeSearch => ("Search or account@address", "Chercher ou compte@adresse", "Buscar o cuenta@dirección"),
    /// Names the button listing the tabs there is no room for.
    HiddenTabs => ("Other tabs", "Autres onglets", "Otras pestañas"),
    /// Names the field holding what a snippet sends.
    SnippetTextLabel => ("Command", "Commande", "Comando"),
    /// Opens every server of a group.
    OpenThem => ("Open them", "Les ouvrir", "Abrirlos"),
    /// Opens several servers in the panes of shared tabs.
    InPanes => ("Group in panes", "Grouper en panneaux", "Agrupar en paneles"),
    /// Opens several servers each in a tab of its own.
    TabEach => ("One tab each", "Un onglet chacun", "Una pestaña cada uno"),
    /// The kind of a line of the palette opening a folder.
    PaletteFolder => ("Folder", "Dossier", "Carpeta"),
    /// The kind of a line of the palette opening a tag.
    PaletteTag => ("Tag", "Tag", "Etiqueta"),
    /// Said in the bar of a ticket past its end.
    TicketPillExpired => ("Expired", "Expiré", "Caducado"),
    /// The same, when pointed at.
    TicketPillExpiredHint => ("Kerberos ticket expired", "Ticket Kerberos expiré", "Ticket Kerberos caducado"),
    /// Title of the ticket dialog.
    TicketTitle => ("Kerberos ticket", "Ticket Kerberos", "Ticket de Kerberos"),
    /// The account of a ticket.
    TicketAccount => (
        "Account (name@REALM)",
        "Compte (nom@ROYAUME)",
        "Cuenta (nombre@DOMINIO)"
    ),
    /// The one-time code.
    TicketCode => (
        "One-time code, if the account needs one",
        "Code à usage unique, si le compte en demande un",
        "Código de un solo uso, si la cuenta lo pide"
    ),
    /// The ticket cache chosen.
    TicketCache => (
        "Ticket cache (empty: that of this computer)",
        "Cache de tickets (vide : celui de cet ordinateur)",
        "Caché de tickets (vacía: la de este equipo)"
    ),
    /// Obtains a ticket.
    GetTicket => ("Get ticket", "Obtenir un ticket", "Obtener ticket"),
    /// Renews a ticket.
    Renew => ("Renew", "Renouveler", "Renovar"),
    /// Stops keeping a ticket.
    StopKeeping => ("Stop watching", "Ne plus suivre", "Dejar de vigilar"),
    /// Lets SGKterm manage the ticket.
    KeepTicket => (
        "Renew this ticket and say when it ends",
        "Renouveler ce ticket et signaler sa fin",
        "Renovar este ticket y avisar cuando termine"
    ),
    /// Keeps the Kerberos password.
    RememberPassword => (
        "Remember the password in the vault",
        "Mémoriser le mot de passe dans le coffre",
        "Guardar la contraseña en el cofre"
    ),
    /// Under the password: the vault holds it already.
    PasswordKept => (
        "Kept in the vault for the account above. Empty: the kept one is used.",
        "Gardé dans le coffre pour le compte ci-dessus. Vide : celui qui est gardé sert.",
        "Se guarda en el cofre para la cuenta de arriba. Vacío: se usa la guardada."
    ),
    /// Under the password: the vault must be opened to read it.
    PasswordInLockedVault => (
        "The vault is locked: it will ask to open to use the kept password.",
        "Le coffre est verrouillé : il demandera à s'ouvrir pour utiliser le mot de passe gardé.",
        "El cofre está bloqueado: pedirá abrirse para usar la contraseña guardada."
    ),
    /// A ticket is being asked for.
    AskingRealm => (
        "Asking the realm…",
        "Interrogation du royaume…",
        "Consultando al dominio…"
    ),
    /// The ticket ended.
    TicketEnded => (
        "No Kerberos ticket is valid any more.",
        "Plus aucun ticket Kerberos n’est valable.",
        "Ya no hay ningún ticket de Kerberos válido."
    ),
    /// The vault holds the password needed for a new ticket.
    TicketNeedsVault => (
        "Unlock the vault to obtain a new Kerberos ticket.",
        "Déverrouillez le coffre pour obtenir un nouveau ticket Kerberos.",
        "Desbloquee el cofre para obtener un nuevo ticket de Kerberos."
    ),
    /// The password is needed to remember it.
    PasswordNeeded => (
        "Type the password.",
        "Saisissez le mot de passe.",
        "Escriba la contraseña."
    ),
    /// The account is needed.
    AccountNeeded => (
        "Type the account.",
        "Saisissez le compte.",
        "Escriba la cuenta."
    ),
    /// The kind of a kept passphrase.
    PassphraseKind => ("Passphrase", "Phrase secrète", "Frase de contraseña"),
    /// A key with a passphrase.
    Protected => ("protected", "protégée", "protegida"),
    /// A key without one.
    Unprotected => ("unprotected", "sans phrase secrète", "sin protección"),
    /// Title of the question about Touch ID.
    TouchIdTitle => (
        "Open the vault with Touch ID",
        "Ouvrir le coffre avec Touch ID",
        "Abrir el cofre con Touch ID"
    ),
    /// What Touch ID does.
    TouchIdExplanation => (
        "Touch ID will open the vault on this Mac. Your master password keeps working.",
        "Touch ID ouvrira le coffre sur ce Mac. Votre mot de passe maître fonctionne toujours.",
        "Touch ID abrirá el cofre en este Mac. Su contraseña maestra sigue funcionando."
    ),
    /// What to watch for.
    TouchIdAdvice => (
        "Only confirm requests you started yourself.",
        "Ne confirmez que les demandes que vous avez déclenchées vous-même.",
        "Confirme solo las peticiones que haya iniciado usted."
    ),
    /// Why disabling Touch ID asks for the master password.
    TouchIdRemoval => (
        "Your master password is used to change the key of the vault: older copies of it will not give access to what you add from now on.",
        "Votre mot de passe maître sert à changer la clé du coffre : ses anciennes copies ne donneront pas accès à ce que vous ajouterez désormais.",
        "Su contraseña maestra sirve para cambiar la clave del cofre: sus copias antiguas no darán acceso a lo que añada a partir de ahora."
    ),
    /// Enables Touch ID.
    EnableTouchId => ("Enable Touch ID", "Activer Touch ID", "Activar Touch ID"),
    /// Disables Touch ID.
    DisableTouchId => ("Disable Touch ID", "Désactiver Touch ID", "Desactivar Touch ID"),
    /// What Touch ID asks the finger for, after the name of the application.
    TouchIdReason => ("open your vault", "ouvrir votre coffre", "abrir su cofre"),
    /// The recent destinations could not be changed.
    RecentNotRemoved => (
        "The list of recent destinations could not be changed.",
        "La liste des destinations récentes n’a pas pu être modifiée.",
        "No se pudo modificar la lista de destinos recientes."
    ),
    /// Searches the terminal.
    Find => ("Find…", "Rechercher…", "Buscar…"),
    /// Goes to what was found above.
    FindOlder => ("Result above", "Résultat plus haut", "Resultado más arriba"),
    /// Goes to what was found below.
    FindNewer => ("Result below", "Résultat plus bas", "Resultado más abajo"),
    /// Goes to the command above in the history.
    PreviousCommand => ("Previous command", "Commande précédente", "Comando anterior"),
    /// Goes to the command below.
    NextCommand => ("Next command", "Commande suivante", "Comando siguiente"),
    /// Copies what a command wrote.
    CopyOutput => ("Copy the output", "Copier la sortie", "Copiar la salida"),
    /// Copies a command.
    CopyCommand => ("Copy the command", "Copier la commande", "Copiar el comando"),
    /// A search found nothing.
    NoResult => ("No result", "Aucun résultat", "Sin resultados"),
    /// A link that is shown but never opened.
    LinkNotOpened => (
        "Not opened: only http, https and mailto addresses are, without an account before the server name.",
        "Non ouvert : seules les adresses http, https et mailto le sont, sans compte devant le nom du serveur.",
        "No se abre: solo las direcciones http, https y mailto, sin cuenta delante del nombre del servidor."
    ),
    /// The previous secret was wrong.
    SecretRefused => (
        "Refused. Try again.",
        "Refusé. Essayez de nouveau.",
        "Rechazado. Inténtelo de nuevo."
    ),
}

impl Language {
    /// Every language.
    pub const ALL: [Language; 3] = [Language::English, Language::French, Language::Spanish];

    /// The language of a locale such as `fr-FR` or `es_ES.UTF-8`; English
    /// for a language SGKterm does not speak.
    pub fn from_locale(locale: &str) -> Self {
        let code = locale.split(['-', '_', '.']).next().unwrap_or_default();
        match code.to_ascii_lowercase().as_str() {
            "fr" => Self::French,
            "es" => Self::Spanish,
            _ => Self::English,
        }
    }

    /// Its code in the settings file.
    pub const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
            Self::Spanish => "es",
        }
    }

    /// The mark of a shared pane.
    pub fn shared_as(self, number: u32) -> String {
        self.choose(
            format!("Shared with agents as no. {number}"),
            format!("Partagé avec les agents sous le no {number}"),
            format!("Compartido con los agentes como n.º {number}"),
        )
    }

    /// The question before a client is let in.
    pub fn let_client_in(self, client: &str) -> String {
        self.choose(
            format!("“{client}” (the name it gives itself) asks to read your shared panes."),
            format!("« {client} » (le nom qu’il se donne) demande à lire vos panneaux partagés."),
            format!("«{client}» (el nombre que se da) pide leer sus paneles compartidos."),
        )
    }

    /// Said after what an agent asks to open, when several servers answer.
    pub fn servers_match(self, names: &[String]) -> String {
        let total = names.len();
        let mut listed = names[..total.min(8)].join(", ");
        if total > 8 {
            listed.push_str(", …");
        }
        self.choose(
            format!("{total} servers match: {listed}"),
            format!("{total} serveurs correspondent : {listed}"),
            format!("{total} servidores coinciden: {listed}"),
        )
    }

    /// The button opening all of them.
    pub fn open_and_share_all(self, total: usize) -> String {
        self.choose(
            format!("Open all {total} and share"),
            format!("Ouvrir les {total} et partager"),
            format!("Abrir los {total} y compartir"),
        )
    }

    /// What then runs alone, where and for how long.
    pub fn runs_unasked_what(self, panes: &[u32]) -> String {
        let numbers: Vec<String> = panes.iter().map(u32::to_string).collect();
        let numbers = numbers.join(", ");
        let one = panes.len() == 1;
        self.choose(
            format!(
                "For 30 minutes, on {}, the agent’s other commands and Ctrl+C run by themselves, stopping what runs there, also what you started.",
                if one { format!("pane no. {numbers} only") } else { format!("panes no. {numbers}") }
            ),
            format!(
                "Pendant 30 minutes, sur {}, les autres commandes de l’agent et Ctrl+C partent seuls, en arrêtant ce qui tourne, même ce que vous avez lancé.",
                if one { format!("le seul panneau no {numbers}") } else { format!("les panneaux nos {numbers}") }
            ),
            format!(
                "Durante 30 minutos, en {}, las demás órdenes del agente y Ctrl+C salen solos, deteniendo lo que se ejecuta, también lo que usted lanzó.",
                if one { format!("el panel n.º {numbers} solamente") } else { format!("los paneles n.º {numbers}") }
            ),
        )
    }

    /// The band shown while commands of agents run without a click.
    pub fn runs_unasked(self, panes: &[u32], minutes: u64) -> String {
        let numbers: Vec<String> = panes.iter().map(u32::to_string).collect();
        let numbers = numbers.join(", ");
        let (en, fr, es) = if panes.len() == 1 {
            ("Pane", "Panneau", "Panel")
        } else {
            ("Panes", "Panneaux", "Paneles")
        };
        self.choose(
            format!("{en} {numbers}: commands without risk run by themselves, {minutes} min left."),
            format!("{fr} {numbers} : les commandes sans risque s’exécutent seules, encore {minutes} min."),
            format!("{es} {numbers}: las órdenes sin riesgo se ejecutan solas, quedan {minutes} min."),
        )
    }

    /// An agent asks for a server to be opened.
    pub fn asks_to_open(self, server: &str) -> String {
        self.choose(
            format!("The agent asks to open “{server}”."),
            format!("L’agent demande à ouvrir « {server} »."),
            format!("El agente pide abrir «{server}»."),
        )
    }

    /// What a proposal is headed by.
    pub fn agent_proposes(self, reason: &str) -> String {
        self.choose(
            format!("The agent proposes: {reason}"),
            format!("L’agent propose : {reason}"),
            format!("El agente propone: {reason}"),
        )
    }

    /// The position of a command in a plan.
    pub fn plan_step(self, step: usize, steps: usize) -> String {
        self.choose(
            format!("Command {step} of {steps}"),
            format!("Commande {step} sur {steps}"),
            format!("Orden {step} de {steps}"),
        )
    }

    /// The panes of a proposal made to a group.
    pub fn for_panes(self, panes: &str) -> String {
        self.choose(
            format!("For panes {panes}"),
            format!("Pour les panneaux {panes}"),
            format!("Para los paneles {panes}"),
        )
    }

    /// A request about a file.
    pub fn asks_file(self, path: &str, write: bool) -> String {
        match write {
            false => self.choose(
                format!("The agent asks to read {path}"),
                format!("L’agent demande à lire {path}"),
                format!("El agente pide leer {path}"),
            ),
            true => self.choose(
                format!("The agent proposes a change to {path}"),
                format!("L’agent propose une modification de {path}"),
                format!("El agente propone un cambio en {path}"),
            ),
        }
    }

    fn choose<T>(self, english: T, french: T, spanish: T) -> T {
        match self {
            Self::English => english,
            Self::French => french,
            Self::Spanish => spanish,
        }
    }

    /// Says that the output of a session is being written to a file.
    pub fn recording_to(self, file: &str) -> String {
        self.choose(
            format!("Recording this session to {file}"),
            format!("Cette session est enregistrée dans {file}"),
            format!("Esta sesión se graba en {file}"),
        )
    }

    /// Says that a recording stopped, and why.
    pub fn recording_stopped(self, reason: &str) -> String {
        self.choose(
            format!("Recording stopped: {reason}"),
            format!("Enregistrement arrêté : {reason}"),
            format!("Grabación detenida: {reason}"),
        )
    }

    /// What a session may record, as a choice.
    pub fn record(self, record: crate::recording::Record) -> &'static str {
        use crate::recording::Record;
        match record {
            Record::Off => self.choose("No", "Non", "No"),
            Record::Text => self.choose("Text to read", "Texte à lire", "Texto para leer"),
            Record::Replay => self.choose(
                "Recording to replay",
                "Enregistrement à rejouer",
                "Grabación para reproducir",
            ),
        }
    }

    /// The name of a kind of file that is synchronised.
    pub fn sync_dataset(self, dataset: crate::file_sync::Dataset) -> &'static str {
        use crate::file_sync::Dataset;
        match dataset {
            Dataset::Inventory => self.choose("Inventory", "Inventaire", "Inventario"),
            Dataset::Snippets => self.choose("Snippets", "Snippets", "Snippets"),
            Dataset::Settings => self.choose("Settings", "Réglages", "Ajustes"),
            Dataset::Vault => self.choose("Vault", "Coffre", "Cofre"),
            Dataset::Kerberos => "Kerberos",
        }
    }

    /// What became of a kind of file in a synchronisation.
    pub fn sync_line(
        self,
        dataset: crate::file_sync::Dataset,
        done: crate::file_sync::Done,
    ) -> String {
        use crate::file_sync::Done;
        let name = self.sync_dataset(dataset);
        let what = match done {
            Done::Alike => self.choose("up to date", "à jour", "al día"),
            Done::Sent => self.choose("sent", "envoyé", "enviado"),
            Done::Received => self.choose("received", "reçu", "recibido"),
            Done::SentOnChoice => self.choose(
                "sent, as you chose",
                "envoyé, comme vous l’avez choisi",
                "enviado, como eligió",
            ),
            Done::ReceivedOnChoice => self.choose(
                "received, as you chose (yours is kept beside it)",
                "reçu, comme vous l’avez choisi (le vôtre est gardé à côté)",
                "recibido, como eligió (el suyo se guarda al lado)",
            ),
            Done::Unreadable => self.choose(
                "not received: this version of SGKterm cannot read it. Update SGKterm; yours is kept and not sent",
                "non reçu : cette version de SGKterm ne sait pas le lire. Mettez SGKterm à jour ; le vôtre est gardé et n’est pas envoyé",
                "no recibido: esta versión de SGKterm no sabe leerlo. Actualice SGKterm; el suyo se conserva y no se envía",
            ),
        };
        format!("{name} : {what}")
    }

    /// Why a synchronisation did not happen.
    pub fn sync_error(self, error: &crate::file_sync::SyncError) -> String {
        use crate::file_sync::SyncError;
        let text: &str = match error {
            SyncError::NotSet | SyncError::AlreadySet => self.choose(
                "The folder is not set up for SGKterm.",
                "Le dossier n’est pas préparé pour SGKterm.",
                "La carpeta no está preparada para SGKterm.",
            ),
            SyncError::WrongPassphrase => self.choose(
                "Wrong passphrase.",
                "Phrase secrète incorrecte.",
                "Frase secreta incorrecta.",
            ),
            SyncError::TooShort => self.choose(
                "A passphrase has at least 8 characters.",
                "Une phrase secrète compte 8 caractères au moins.",
                "Una frase secreta tiene al menos 8 caracteres.",
            ),
            SyncError::Mismatch => self.choose(
                "The two passphrases differ.",
                "Les deux phrases secrètes diffèrent.",
                "Las dos frases secretas difieren.",
            ),
            SyncError::NoFolder => self.choose(
                "The shared folder does not exist.",
                "Le dossier partagé n’existe pas.",
                "La carpeta compartida no existe.",
            ),
            SyncError::Tampered => self.choose(
                "A file of the folder was changed, cut or is not from SGKterm.",
                "Un fichier du dossier a été modifié, coupé, ou n’est pas de SGKterm.",
                "Un archivo de la carpeta fue modificado, cortado o no es de SGKterm.",
            ),
            SyncError::Undecided => self.choose(
                "Files changed on both sides need a choice.",
                "Des fichiers modifiés des deux côtés demandent un choix.",
                "Los archivos modificados en ambos lados requieren una elección.",
            ),
            SyncError::Io(why) => return why.clone(),
        };
        text.to_owned()
    }

    /// Why a Kerberos configuration or certificate cannot be used.
    pub fn kerberos_problem(self, problem: &Problem) -> String {
        let said = |english: &str, french: &str, spanish: &str| match self {
            Self::English => english.to_owned(),
            Self::French => french.to_owned(),
            Self::Spanish => spanish.to_owned(),
        };
        match problem {
            Problem::TooLarge => said("Too large.", "Trop grand.", "Demasiado grande."),
            Problem::LineTooLong(line) => said(
                &format!("Line {line} is too long."),
                &format!("La ligne {line} est trop longue."),
                &format!("La línea {line} es demasiado larga."),
            ),
            Problem::Module(line) => said(
                &format!("Line {line}: “module” would load a library."),
                &format!("Ligne {line} : « module » chargerait une bibliothèque."),
                &format!("Línea {line}: «module» cargaría una biblioteca."),
            ),
            Problem::BadName(name) => said(
                &format!("Name “{}”: letters, digits, - and _ only.", printable(name)),
                &format!(
                    "Nom « {} » : lettres, chiffres, - et _ seulement.",
                    printable(name)
                ),
                &format!("Nombre «{}»: solo letras, cifras, - y _.", printable(name)),
            ),
            Problem::Twice(name) => said(
                &format!("Two certificates are called {}.", printable(name)),
                &format!("Deux certificats s’appellent {}.", printable(name)),
                &format!("Dos certificados se llaman {}.", printable(name)),
            ),
            Problem::NotACertificate => said(
                "This is not a certificate.",
                "Ce n’est pas un certificat.",
                "No es un certificado.",
            ),
            Problem::PrivateKey => said(
                "This file holds a private key: keep it elsewhere.",
                "Ce fichier contient une clé privée : gardez-la ailleurs.",
                "Este archivo contiene una clave privada: guárdela en otro sitio.",
            ),
            Problem::UnknownMarker(name) => said(
                &format!("No certificate is called {}.", printable(name)),
                &format!("Aucun certificat ne s’appelle {}.", printable(name)),
                &format!("Ningún certificado se llama {}.", printable(name)),
            ),
            Problem::Unreadable(why) => said(
                &format!("Kerberos cannot read this text: {}", printable(why)),
                &format!("Kerberos ne peut pas lire ce texte : {}", printable(why)),
                &format!("Kerberos no puede leer este texto: {}", printable(why)),
            ),
            Problem::Damaged => said(
                "kerberos.toml is damaged; it is left as it is.",
                "kerberos.toml est abîmé ; il est laissé tel quel.",
                "kerberos.toml está dañado; se deja tal cual.",
            ),
            Problem::Changed => said(
                "It changed meanwhile: look again.",
                "Elle a changé entre-temps : regardez à nouveau.",
                "Cambió mientras tanto: mire de nuevo.",
            ),
            Problem::Mismatch => said(
                "The fingerprint is not the one expected.",
                "L’empreinte n’est pas celle attendue.",
                "La huella no es la esperada.",
            ),
            Problem::Server(why) => said(
                &format!("The server gave no certificate: {}", printable(why)),
                &format!(
                    "Le serveur n’a pas donné de certificat : {}",
                    printable(why)
                ),
                &format!("El servidor no dio ningún certificado: {}", printable(why)),
            ),
            Problem::ServerName => said(
                "Type the name of the server alone.",
                "Saisissez le nom du serveur seul.",
                "Escriba solo el nombre del servidor.",
            ),
            Problem::File(why) => said(
                &format!("A file could not be written: {}", printable(why)),
                &format!("Un fichier n’a pas pu être écrit : {}", printable(why)),
                &format!("No se pudo escribir un archivo: {}", printable(why)),
            ),
        }
    }

    /// Says that a command ended, as a notification body.
    pub fn command_finished(self, finished: &crate::command_end::Finished) -> String {
        let secs = finished.took.as_secs();
        let (hours, minutes, seconds) = (secs / 3600, secs % 3600 / 60, secs % 60);
        // The two largest units that are not nothing.
        let took = if hours > 0 {
            format!("{hours} h {minutes} min")
        } else if minutes > 0 {
            format!("{minutes} min {seconds} s")
        } else {
            format!("{seconds} s")
        };
        match finished.status {
            Some(status) if status != 0 => self.choose(
                format!("Failed with status {status} after {took}"),
                format!("Échec, code {status}, après {took}"),
                format!("Falló con código {status} tras {took}"),
            ),
            _ => self.choose(
                format!("Finished after {took}"),
                format!("Terminée après {took}"),
                format!("Terminado tras {took}"),
            ),
        }
    }

    /// Says that the program of a terminal has ended.
    pub fn process_ended(self, status: Option<u32>) -> String {
        match status {
            Some(status) => self.choose(
                format!("Process ended with status {status}."),
                format!("Processus terminé avec le code {status}."),
                format!("El proceso terminó con el estado {status}."),
            ),
            None => self
                .choose(
                    "Process ended.",
                    "Processus terminé.",
                    "El proceso terminó.",
                )
                .to_owned(),
        }
    }

    /// Says that no program could be started in a terminal.
    pub fn cannot_start(self, reason: &str) -> String {
        self.choose(
            format!("Cannot start the terminal: {reason}"),
            format!("Impossible de démarrer le terminal : {reason}"),
            format!("No se puede iniciar el terminal: {reason}"),
        )
    }

    /// Says that the settings file was not applied.
    pub fn invalid_settings(self, reason: &str) -> String {
        self.choose(
            format!("The settings file was not applied: {reason}"),
            format!("Le fichier de réglages n’a pas été appliqué : {reason}"),
            format!("No se aplicó el archivo de ajustes: {reason}"),
        )
    }

    /// A setting as it applies: its name, value and origin, already worded.
    pub fn sheet_line(self, label: &str, value: &str, origin: &str) -> String {
        self.choose(
            format!("{label}: {value} ({origin})"),
            format!("{label} : {value} ({origin})"),
            format!("{label}: {value} ({origin})"),
        )
    }

    /// A named value: `Server: example`.
    pub(crate) fn labelled(self, label: Text, value: &str) -> String {
        let label = self.text(label);
        let value = printable(value);
        self.choose(
            format!("{label}: {value}"),
            format!("{label} : {value}"),
            format!("{label}: {value}"),
        )
    }

    /// Offers to change theme with the appearance of the system, for an
    /// operating system named as in `std::env::consts::OS`.
    pub fn follow_system(self, os: &str) -> &'static str {
        if os == "macos" {
            self.choose(
                "Follow the macOS appearance",
                "Suivre l’apparence de macOS",
                "Seguir la apariencia de macOS",
            )
        } else {
            self.choose(
                "Follow the system appearance",
                "Suivre l’apparence du système",
                "Seguir la apariencia del sistema",
            )
        }
    }

    /// Names one appearance of the system.
    pub fn when_system(self, os: &str, dark: bool) -> &'static str {
        match (os == "macos", dark) {
            (true, false) => self.choose(
                "When macOS is light",
                "Quand macOS est en clair",
                "Cuando macOS está en claro",
            ),
            (true, true) => self.choose(
                "When macOS is dark",
                "Quand macOS est en sombre",
                "Cuando macOS está en oscuro",
            ),
            (false, false) => self.choose(
                "When the system is light",
                "Quand le système est en clair",
                "Cuando el sistema está en claro",
            ),
            (false, true) => self.choose(
                "When the system is dark",
                "Quand le système est en sombre",
                "Cuando el sistema está en oscuro",
            ),
        }
    }

    /// Names the options of the configuration that a connection does not honour.
    pub fn ignored_options(self, server: &str, options: &[String]) -> String {
        let server = printable(server);
        let options = printable(&options.join(", "));
        self.choose(
            format!("SSH configuration, ignored for {server}: {options}"),
            format!("Configuration SSH, ignoré pour {server} : {options}"),
            format!("Configuración SSH, ignorado para {server}: {options}"),
        )
    }

    /// That the vault holds a password for this account.
    pub fn kept_for(self, account: &str) -> String {
        match self {
            Self::English => format!("One is already kept for {account}."),
            Self::French => format!("Un mot de passe est déjà gardé pour {account}."),
            Self::Spanish => format!("Ya hay una guardada para {account}."),
        }
    }

    /// That a password for another account would never be sent.
    pub fn connects_as(self, user: &str) -> String {
        match self {
            Self::English => format!("This server connects as {user}: it is not sent."),
            Self::French => format!("Ce serveur se connecte avec {user} : il n’est pas envoyé."),
            Self::Spanish => format!("Este servidor conecta como {user}: no se envía."),
        }
    }

    /// That it holds none.
    pub fn none_kept_for(self, account: &str) -> String {
        match self {
            Self::English => format!("None is kept for {account}."),
            Self::French => format!("Aucun mot de passe gardé pour {account}."),
            Self::Spanish => format!("No hay ninguna guardada para {account}."),
        }
    }

    /// Says why the vault did not do what was asked.
    pub fn vault_error(self, error: &VaultError) -> String {
        let fixed = |english: &str, french: &str, spanish: &str| {
            self.choose(english, french, spanish).to_owned()
        };
        match error {
            VaultError::Absent => fixed(
                "There is no vault.",
                "Il n’y a pas de coffre.",
                "No hay ningún cofre.",
            ),
            VaultError::Exists => fixed(
                "A vault already exists.",
                "Un coffre existe déjà.",
                "Ya existe un cofre.",
            ),
            VaultError::Locked => fixed(
                "The vault is locked.",
                "Le coffre est verrouillé.",
                "El cofre está bloqueado.",
            ),
            VaultError::TooShort => fixed(
                "The master password needs at least 8 characters.",
                "Le mot de passe maître doit compter au moins 8 caractères.",
                "La contraseña maestra necesita al menos 8 caracteres.",
            ),
            VaultError::WrongPassword => fixed(
                "This password does not open the vault.",
                "Ce mot de passe n’ouvre pas le coffre.",
                "Esta contraseña no abre el cofre.",
            ),
            VaultError::Corrupt => fixed(
                "The vault file is damaged.",
                "Le fichier du coffre est endommagé.",
                "El archivo del cofre está dañado.",
            ),
            VaultError::Unsupported => fixed(
                "The vault comes from a newer version of SGKterm.",
                "Le coffre vient d’une version plus récente de SGKterm.",
                "El cofre procede de una versión más reciente de SGKterm.",
            ),
            VaultError::Device(reason) => {
                let reason = printable(reason);
                self.choose(
                    format!("Touch ID cannot be used: {reason}"),
                    format!("Touch ID est inutilisable : {reason}"),
                    format!("No se puede usar Touch ID: {reason}"),
                )
            }
            VaultError::File(reason) => {
                let reason = printable(reason);
                self.choose(
                    format!("Cannot use the vault file: {reason}"),
                    format!("Fichier du coffre inutilisable : {reason}"),
                    format!("No se puede usar el archivo del cofre: {reason}"),
                )
            }
        }
    }

    /// Says why a key was not created.
    pub fn key_error(self, error: &KeyError) -> String {
        match error {
            KeyError::Name => self
                .choose(
                    "This is not a file name for a key.",
                    "Ce n’est pas un nom de fichier de clé.",
                    "Este no es un nombre de archivo para una clave.",
                )
                .to_owned(),
            KeyError::Exists => self
                .choose(
                    "A file of that name already exists.",
                    "Un fichier de ce nom existe déjà.",
                    "Ya existe un archivo con ese nombre.",
                )
                .to_owned(),
            KeyError::Failed(reason) => {
                let reason = printable(reason);
                self.choose(
                    format!("The key could not be created: {reason}"),
                    format!("La clé n’a pas pu être créée : {reason}"),
                    format!("No se pudo crear la clave: {reason}"),
                )
            }
        }
    }

    /// Says why a file was not taken as a theme.
    pub fn theme_error(self, file: &str, error: &ThemeError) -> String {
        let file = printable(file);
        let reason = match error {
            ThemeError::Unreadable(reason) => printable(reason),
            ThemeError::TooLarge => self
                .choose(
                    "too large for a theme",
                    "trop volumineux pour un thème",
                    "demasiado grande para un tema",
                )
                .to_owned(),
            ThemeError::Malformed => self
                .choose(
                    "not a theme file",
                    "ce n’est pas un fichier de thème",
                    "no es un archivo de tema",
                )
                .to_owned(),
            ThemeError::BadName => self
                .choose(
                    "this name cannot be used",
                    "ce nom ne peut pas servir",
                    "este nombre no puede usarse",
                )
                .to_owned(),
            ThemeError::Taken(name) => {
                let name = printable(name);
                self.choose(
                    format!("a theme is already called “{name}”"),
                    format!("un thème s’appelle déjà « {name} »"),
                    format!("ya hay un tema llamado «{name}»"),
                )
            }
            ThemeError::BadOpacity => self.choose(
                "The opacity is a number from 10 to 100".to_owned(),
                "L’opacité est un nombre de 10 à 100".to_owned(),
                "La opacidad es un número de 10 a 100".to_owned(),
            ),
            ThemeError::BadColour(colour) => {
                let colour = printable(colour);
                self.choose(
                    format!("“{colour}” is not a colour such as #1a2b3c"),
                    format!("« {colour} » n’est pas une couleur comme #1a2b3c"),
                    format!("«{colour}» no es un color como #1a2b3c"),
                )
            }
            ThemeError::NoSuchTheme => self
                .choose(
                    "this theme is gone",
                    "ce thème n’existe plus",
                    "este tema ya no existe",
                )
                .to_owned(),
            ThemeError::Missing(colour) => {
                let colour = printable(colour);
                self.choose(
                    format!("missing colour “{colour}”"),
                    format!("couleur « {colour} » absente"),
                    format!("falta el color «{colour}»"),
                )
            }
        };
        self.choose(
            format!("{file}: {reason}"),
            format!("{file} : {reason}"),
            format!("{file}: {reason}"),
        )
    }

    /// Says why a typed destination gives no route.
    pub fn route_error(self, error: &RouteError) -> String {
        match error {
            RouteError::NoServer => self
                .choose(
                    "Type the address of a server.",
                    "Saisissez l’adresse d’un serveur.",
                    "Escriba la dirección de un servidor.",
                )
                .to_owned(),
            RouteError::ProxyCommand(server) => {
                let server = printable(server);
                self.choose(
                    format!(
                        "{server} is reached through a ProxyCommand, which SGKterm does not \
                         run. Connecting directly would bypass that route."
                    ),
                    format!(
                        "{server} s’atteint par un ProxyCommand, que SGKterm n’exécute pas. \
                         Une connexion directe contournerait ce chemin."
                    ),
                    format!(
                        "A {server} se llega con un ProxyCommand, que SGKterm no ejecuta. \
                         Una conexión directa evitaría ese camino."
                    ),
                )
            }
            RouteError::JumpLoop(server) => {
                let server = printable(server);
                self.choose(
                    format!("The jump hosts lead back to {server}."),
                    format!("Les rebonds ramènent à {server}."),
                    format!("Los saltos vuelven a {server}."),
                )
            }
            RouteError::Config { file, line, option } => {
                let place = printable(&format!("{}:{line}", file.display()));
                let option = printable(option);
                self.choose(
                    format!("Cannot read the option {option} at {place}."),
                    format!("Option {option} illisible à {place}."),
                    format!("No se puede leer la opción {option} en {place}."),
                )
            }
            RouteError::Ambiguous { name, candidates } => {
                // A long list would hide what follows.
                const SHOWN: usize = 5;
                let name = printable(name);
                let mut listed = printable(&candidates[..candidates.len().min(SHOWN)].join(", "));
                if candidates.len() > SHOWN {
                    listed = format!("{listed} (+{})", candidates.len() - SHOWN);
                }
                self.choose(
                    format!("Several servers are named “{name}”. Write one of: {listed}."),
                    format!("Plusieurs serveurs s’appellent « {name} ». Écrivez : {listed}."),
                    format!("Varios servidores se llaman «{name}». Escriba: {listed}."),
                )
            }
            RouteError::Unlinked(name) => {
                let name = printable(name);
                self.choose(
                    format!("The SSH configuration no longer has the name of “{name}”."),
                    format!("La configuration SSH n’a plus le nom de « {name} »."),
                    format!("La configuración SSH ya no tiene el nombre de «{name}»."),
                )
            }
            RouteError::UnknownIdentity(name) => {
                let name = printable(name);
                self.choose(
                    format!("No identity named “{name}” is offered for this server."),
                    format!("Aucune identité nommée « {name} » n’est proposée pour ce serveur."),
                    format!("Ninguna identidad llamada «{name}» se ofrece para este servidor."),
                )
            }
            RouteError::Unreadable(reason) => {
                let reason = printable(reason);
                self.choose(
                    format!("Cannot read the SSH configuration: {reason}"),
                    format!("Configuration SSH illisible : {reason}"),
                    format!("No se puede leer la configuración SSH: {reason}"),
                )
            }
            RouteError::Invalid(destination) => {
                let destination = printable(destination);
                self.choose(
                    format!("“{destination}” is not a valid destination."),
                    format!("« {destination} » n’est pas une destination valide."),
                    format!("«{destination}» no es un destino válido."),
                )
            }
        }
    }

    /// Says how far a connection has come, when there is something to say.
    pub fn progress(self, step: &Progress) -> Option<String> {
        match step {
            Progress::Connecting { server } => Some(self.choose(
                format!("Connecting to {server}…"),
                format!("Connexion à {server}…"),
                format!("Conectando con {server}…"),
            )),
            Progress::Authenticating { server } => Some(self.choose(
                format!("Authenticating on {server}…"),
                format!("Authentification sur {server}…"),
                format!("Autenticando en {server}…"),
            )),
            Progress::Connected => None,
            Progress::AgentLent { server } => Some(self.choose(
                format!("Agent forwarding: {server} may use your SSH keys while this session is open."),
                format!("Transfert d’agent : {server} peut se servir de vos clés SSH tant que cette session est ouverte."),
                format!("Reenvío del agente: {server} puede usar sus claves SSH mientras dure esta sesión."),
            )),
            Progress::NoAgentToLend { server } => Some(self.choose(
                format!("Agent forwarding to {server}: no SSH agent answers on this computer."),
                format!("Transfert d’agent vers {server} : aucun agent SSH ne répond sur ce poste."),
                format!("Reenvío del agente a {server}: ningún agente SSH responde en este equipo."),
            )),
            // Said by the diagnosis, which alone asks for them.
            Progress::Step(_) => None,
            Progress::SecretNotSaved => Some(
                self.choose(
                    "The secret could not be saved in the vault.",
                    "Le secret n’a pas pu être enregistré dans le coffre.",
                    "No se pudo guardar el secreto en el cofre.",
                )
                .to_owned(),
            ),
            Progress::AwaitingAccount { account } => Some(self.choose(
                format!("Waiting: another connection is trying a saved password of {account}."),
                format!("En attente : une autre connexion essaie un mot de passe gardé de {account}."),
                format!("En espera: otra conexión prueba una contraseña guardada de {account}."),
            )),
            Progress::Listening { port } => Some(self.choose(
                format!("Listening on port {port}."),
                format!("À l’écoute sur le port {port}."),
                format!("A la escucha en el puerto {port}."),
            )),
            Progress::ForwardFailed { destination } => {
                let destination = printable(destination);
                Some(self.choose(
                    format!("Could not reach {destination}."),
                    format!("{destination} n’a pas pu être joint."),
                    format!("No se pudo conectar con {destination}."),
                ))
            }
            Progress::KeptPasswordHeld { account } => Some(self.choose(
                format!("A saved password of {account} was just refused: this one is not sent on its own."),
                format!("Un mot de passe gardé de {account} vient d’être refusé : celui-ci n’est pas envoyé d’office."),
                format!("Se acaba de rechazar una contraseña guardada de {account}: esta no se envía sola."),
            )),
            Progress::KerberosFailed { server, failure } => {
                let reason = self.kerberos_failure(failure);
                Some(self.choose(
                    format!("Kerberos did not open {server}: {reason}."),
                    format!("Kerberos n’a pas ouvert {server} : {reason}."),
                    format!("Kerberos no abrió {server}: {reason}."),
                ))
            }
        }
    }

    /// Says that a server did not answer, so that no ticket was asked for it.
    pub fn unanswered(self, server: &str) -> String {
        let server = printable(server);
        self.choose(
            format!("Cannot reach {server}: no ticket asked for. Check your network."),
            format!("{server} est injoignable : aucun ticket demandé. Vérifiez votre réseau."),
            format!("No se puede acceder a {server}: no se pide ticket. Compruebe su red."),
        )
    }

    /// Says that connections wait for a ticket.
    pub fn ticket_awaited(self, count: usize) -> String {
        if count == 1 {
            return self
                .choose(
                    "A server of the directory waits for a ticket.",
                    "Un serveur de l’annuaire attend un ticket.",
                    "Un servidor del directorio espera un ticket.",
                )
                .to_owned();
        }
        self.choose(
            format!("{count} servers of the directory wait for a ticket."),
            format!("{count} serveurs de l’annuaire attendent un ticket."),
            format!("{count} servidores del directorio esperan un ticket."),
        )
    }

    /// Says where the user stands with their realm.
    pub fn ticket_status(self, status: &TicketStatus, now: SystemTime) -> String {
        match status {
            TicketStatus::Absent => self
                .choose(
                    "No Kerberos ticket.",
                    "Aucun ticket Kerberos.",
                    "Sin ticket de Kerberos.",
                )
                .to_owned(),
            TicketStatus::Valid(held) => {
                let principal = printable(&held.principal);
                let left = duration(held.ends.duration_since(now).unwrap_or_default());
                let valid = self.choose(
                    format!("{principal}: ticket valid for {left}."),
                    format!("{principal} : ticket valable encore {left}."),
                    format!("{principal}: ticket válido durante {left}."),
                );
                let renewable = held
                    .renewable_until
                    .filter(|&until| until > held.ends)
                    .and_then(|until| until.duration_since(now).ok());
                match renewable {
                    None => valid,
                    Some(left) => {
                        let left = duration(left);
                        let more = self.choose(
                            format!("Renewable for {left}."),
                            format!("Renouvelable pendant {left}."),
                            format!("Renovable durante {left}."),
                        );
                        format!("{valid} {more}")
                    }
                }
            }
            TicketStatus::Expired(held) => {
                let principal = printable(&held.principal);
                self.choose(
                    format!("{principal}: the ticket has expired."),
                    format!("{principal} : le ticket a expiré."),
                    format!("{principal}: el ticket ha caducado."),
                )
            }
        }
    }

    /// Says why no ticket was obtained or renewed.
    pub fn login_error(self, error: &LoginError) -> String {
        let said = match error {
            LoginError::WrongPassword => self.choose(
                "Wrong password or one-time code.",
                "Mot de passe ou code à usage unique refusé.",
                "Contraseña o código de un solo uso incorrectos.",
            ),
            LoginError::UnknownAccount => self.choose(
                "The realm knows no such account.",
                "Le royaume ne connaît pas ce compte.",
                "El dominio no conoce esa cuenta.",
            ),
            LoginError::PasswordExpired => self.choose(
                "The password has expired: change it, then sign in again.",
                "Le mot de passe a expiré : changez-le, puis recommencez.",
                "La contraseña ha caducado: cámbiela y vuelva a intentarlo.",
            ),
            LoginError::CodeRequired => self.choose(
                "This account needs a one-time code.",
                "Ce compte demande un code à usage unique.",
                "Esta cuenta pide un código de un solo uso.",
            ),
            LoginError::Revoked => self.choose(
                "The account is locked or disabled.",
                "Le compte est verrouillé ou désactivé.",
                "La cuenta está bloqueada o desactivada.",
            ),
            LoginError::ClockSkew => self.choose(
                "The clock of this computer differs too much from that of the realm.",
                "L’horloge de cet ordinateur s’écarte trop de celle du royaume.",
                "El reloj de este equipo difiere demasiado del del dominio.",
            ),
            LoginError::NoKdc => self.choose(
                "No Kerberos server of the realm answered.",
                "Aucun serveur Kerberos du royaume n’a répondu.",
                "Ningún servidor Kerberos del dominio respondió.",
            ),
            LoginError::NoArmor(error) => {
                let reason = printable(&error.to_string());
                return self.choose(
                    format!(
                        "The one-time code cannot be protected: {reason}. Check that this \
                         computer knows the authority of the realm."
                    ),
                    format!(
                        "Le code à usage unique ne peut pas être protégé : {reason}. Vérifiez \
                         que cet ordinateur connaît l’autorité du royaume."
                    ),
                    format!(
                        "No se puede proteger el código de un solo uso: {reason}. Compruebe \
                         que este equipo conoce la autoridad del dominio."
                    ),
                );
            }
            LoginError::Other(error) => return printable(&error.to_string()),
        };
        said.to_owned()
    }

    /// Says where the list of servers stands.
    pub fn inventory_status(
        self,
        running: bool,
        ticket: bool,
        inventory: &Inventory,
        now: SystemTime,
    ) -> String {
        if running {
            return self
                .choose(
                    "Reading the directory…",
                    "Lecture de l’annuaire…",
                    "Leyendo el directorio…",
                )
                .to_owned();
        }
        match (inventory.realm(), inventory.read_at()) {
            (Some(realm), Some(read_at)) => {
                let realm = printable(realm);
                let count = inventory.servers().len();
                let ago = duration(now.duration_since(read_at).unwrap_or_default());
                let kind = inventory.kind().name();
                self.choose(
                    format!("{count} servers of {realm} ({kind}), read {ago} ago."),
                    format!("{count} serveurs de {realm} ({kind}), lus il y a {ago}."),
                    format!("{count} servidores de {realm} ({kind}), leídos hace {ago}."),
                )
            }
            _ if ticket => self
                .choose(
                    "The directory was not read yet.",
                    "L’annuaire n’a pas encore été lu.",
                    "El directorio todavía no se ha leído.",
                )
                .to_owned(),
            _ => self
                .choose(
                    "A valid Kerberos ticket is needed to read the directory.",
                    "Il faut un ticket Kerberos valable pour lire l’annuaire.",
                    "Se necesita un ticket de Kerberos válido para leer el directorio.",
                )
                .to_owned(),
        }
    }

    /// Title of what the application says of itself.
    pub fn about_title(self, name: &str) -> String {
        self.choose(
            format!("About {name}"),
            format!("À propos de {name}"),
            format!("Acerca de {name}"),
        )
    }

    /// The version of the application.
    pub fn version(self, version: &str) -> String {
        self.choose(
            format!("Version {version}"),
            format!("Version {version}"),
            format!("Versión {version}"),
        )
    }

    /// The title of the notification that a newer version is in the package
    /// manager of the system.
    pub fn update_available(self, version: &str) -> String {
        self.choose(
            format!("SGKterm {version} is available"),
            format!("SGKterm {version} est disponible"),
            format!("SGKterm {version} está disponible"),
        )
    }

    /// What to do about it, the command being the one of the package manager.
    pub fn update_with(self, command: &str) -> String {
        self.choose(
            format!("Update it with your package manager: {command}"),
            format!("Mettez-le à jour avec votre gestionnaire de paquets : {command}"),
            format!("Actualícelo con su gestor de paquetes: {command}"),
        )
    }

    /// Says that an application is already open with the same files.
    pub fn already_open(self, name: &str) -> String {
        self.choose(
            format!("{name} is already open. Use the window it has, or quit it first: two would write over each other’s files."),
            format!("{name} est déjà ouvert. Utilisez sa fenêtre, ou quittez-le d’abord : deux exemplaires écraseraient leurs fichiers."),
            format!("{name} ya está abierto. Use su ventana o salga primero: dos a la vez se sobrescribirían los archivos."),
        )
    }

    /// Offers to connect to what is typed in the search.
    pub fn connect_to(self, destination: &str) -> String {
        let destination = printable(destination);
        self.choose(
            format!("↩ Connect to {destination}"),
            format!("↩ Se connecter à {destination}"),
            format!("↩ Conectar a {destination}"),
        )
    }

    /// Offers to run a command on every server of what is pointed at.
    pub fn run_all(self, count: usize) -> String {
        self.choose(
            format!("Run a command ({count})…"),
            format!("Exécuter une commande ({count})…"),
            format!("Ejecutar un comando ({count})…"),
        )
    }

    /// The title of the question asking the command to run on `count` servers.
    pub fn group_command_title(self, count: usize) -> String {
        self.choose(
            format!("Run a command on {count} servers"),
            format!("Exécuter une commande sur {count} serveurs"),
            format!("Ejecutar un comando en {count} servidores"),
        )
    }

    /// Offers to open every server of what is shown or pointed at.
    pub fn open_all(self, count: usize) -> String {
        self.choose(
            format!("Open all ({count})"),
            format!("Tout ouvrir ({count})"),
            format!("Abrir todo ({count})"),
        )
    }

    /// The same, naming what holds them.
    pub fn open_all_named(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Open all: {name}"),
            format!("Tout ouvrir : {name}"),
            format!("Abrir todo: {name}"),
        )
    }

    /// The size of a file of `bytes`, in the unit that fits.
    pub fn file_size(self, bytes: u64) -> String {
        let byte = self.choose("B", "o", "B");
        if bytes < 1024 {
            return format!("{bytes} {byte}");
        }
        let bytes = u128::from(bytes);
        let mut unit: u128 = 1024;
        let mut prefix = "K";
        for larger in ["M", "G", "T"] {
            if bytes < unit * 1024 {
                break;
            }
            unit *= 1024;
            prefix = larger;
        }
        // Rounded to a tenth under ten of the unit, to the unit above.
        let tenths = (bytes * 10 + unit / 2) / unit;
        let amount = if tenths < 100 {
            let point = self.choose(".", ",", ",");
            format!("{}{point}{}", tenths / 10, tenths % 10)
        } else {
            ((bytes + unit / 2) / unit).to_string()
        };
        format!("{amount} {prefix}{byte}")
    }

    /// What an entry of a folder is.
    pub fn file_kind(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Folder => self.choose("Folder", "Dossier", "Carpeta"),
            Kind::File => self.choose("File", "Fichier", "Archivo"),
            Kind::Link => self.choose("Link", "Lien", "Enlace"),
            Kind::Other => self.choose("Other", "Autre", "Otro"),
        }
    }

    /// How long ago a file was last written.
    pub fn file_changed(self, age: Duration) -> String {
        let minutes = age.as_secs() / 60;
        let said = match minutes {
            0 => {
                return self
                    .choose(
                        "changed just now",
                        "modifié à l’instant",
                        "modificado ahora mismo",
                    )
                    .to_owned();
            }
            1..60 => format!("{minutes} min"),
            60..1440 => format!("{} h", minutes / 60),
            _ => {
                let day = self.choose("d", "j", "d");
                format!("{} {day}", minutes / 1440)
            }
        };
        self.choose(
            format!("changed {said} ago"),
            format!("modifié il y a {said}"),
            format!("modificado hace {said}"),
        )
    }

    /// Why a folder cannot be read: the folder of the account when none is
    /// named.
    pub fn files_problem(self, folder: Option<&str>, error: &FilesError) -> String {
        let why = match error {
            FilesError::Unavailable => {
                return self
                    .choose(
                        "This server gives no access to its files.",
                        "Ce serveur ne donne pas accès à ses fichiers.",
                        "Este servidor no da acceso a sus archivos.",
                    )
                    .to_owned();
            }
            FilesError::Missing => self.choose("not found", "introuvable", "no encontrada"),
            FilesError::Denied => self.choose("access denied", "accès refusé", "acceso denegado"),
            FilesError::Refused(_) => self.choose(
                "refused by the server",
                "refusé par le serveur",
                "rechazado por el servidor",
            ),
            FilesError::Lost => self.choose(
                "the server stopped answering",
                "le serveur ne répond plus",
                "el servidor dejó de responder",
            ),
            FilesError::Unreadable(_) => self.choose(
                "the answer of the server cannot be read",
                "la réponse du serveur est illisible",
                "no se puede leer la respuesta del servidor",
            ),
        };
        let reason = match error {
            FilesError::Refused(reason) if !reason.is_empty() => {
                format!(" ({})", printable(reason))
            }
            _ => String::new(),
        };
        let folder = match folder {
            Some(folder) => printable(folder),
            None => self.text(Text::FilesHome).to_owned(),
        };
        let colon = self.choose(":", " :", ":");
        format!("{folder}{colon} {why}{reason}.")
    }

    /// Says under which account the terminal and the files are.
    pub fn files_account(self, login: &str, shell: &str) -> String {
        if login == shell {
            let account = self.choose("Account", "Compte", "Cuenta");
            let colon = self.choose(":", " :", ":");
            return format!("{account}{colon} {login}");
        }
        let (terminal, files) = self.choose(
            ("Terminal", "files"),
            ("Terminal", "fichiers"),
            ("Terminal", "archivos"),
        );
        let colon = self.choose(":", " :", ":");
        format!("{terminal}{colon} {shell} · {files}{colon} {login}")
    }

    /// Says what that line means.
    pub fn files_account_tip(self, login: &str, shell: &str) -> String {
        if login == shell {
            return self
                .choose(
                    "The terminal and the files use this account.",
                    "Le terminal et les fichiers utilisent ce compte.",
                    "El terminal y los archivos usan esta cuenta.",
                )
                .to_owned();
        }
        match self {
            Self::English => format!(
                "The files keep the rights of {login}, the account of the connection, not those of {shell}."
            ),
            Self::French => format!(
                "Les fichiers gardent les droits de {login}, le compte de la connexion, et non ceux de {shell}."
            ),
            Self::Spanish => format!(
                "Los archivos conservan los derechos de {login}, la cuenta de la conexión, y no los de {shell}."
            ),
        }
    }

    /// Said of the button going to the folder of the terminal.
    pub fn files_terminal_folder(self, folder: &str) -> String {
        let said = self.choose(
            "Folder of the terminal",
            "Dossier du terminal",
            "Carpeta del terminal",
        );
        let colon = self.choose(":", " :", ":");
        format!("{said}{colon} {folder}")
    }

    /// Said of it when the terminal speaks from another machine.
    pub fn files_terminal_elsewhere(self, machine: &str) -> String {
        let said = self.choose(
            "The terminal is on another machine",
            "Le terminal est sur une autre machine",
            "El terminal está en otra máquina",
        );
        let colon = self.choose(":", " :", ":");
        format!("{said}{colon} {machine}")
    }

    /// How far a transfer is.
    pub fn transfer_progress(self, done: u64, total: u64) -> String {
        let of = self.choose("of", "sur", "de");
        format!("{} {of} {}", self.file_size(done), self.file_size(total))
    }

    /// The words of a choice about a transfer of the file `name`.
    pub fn transfer_choice(self, choice: Choice, sends: bool, name: &str) -> String {
        let said = match choice {
            Choice::Replace if sends => self.choose(
                "Replace by renaming",
                "Remplacer par renommage",
                "Reemplazar renombrando",
            ),
            Choice::Replace => self.choose("Replace", "Remplacer", "Reemplazar"),
            Choice::ReplaceInPlace => {
                self.choose("Write over it", "Écrire sur place", "Sobrescribir")
            }
            Choice::KeepBoth => self.choose("Keep both", "Garder les deux", "Conservar ambos"),
            Choice::Rename => {
                let save = self.choose("Save as", "Enregistrer sous", "Guardar como");
                return format!("{save} {name}");
            }
            Choice::Resume => self.choose("Go on", "Reprendre", "Continuar"),
            Choice::Restart => self.choose("Start again", "Recommencer", "Empezar de nuevo"),
            Choice::Start => self.choose("Copy", "Copier", "Copiar"),
            Choice::Delete => self.choose("Delete", "Supprimer", "Eliminar"),
            Choice::Skip => self.choose("Skip", "Ignorer", "Omitir"),
        };
        said.to_owned()
    }

    /// Said when an edited file was written back to the server.
    pub fn edit_saved(self, name: &str) -> String {
        let said = self.choose(
            "saved on the server",
            "enregistré sur le serveur",
            "guardado en el servidor",
        );
        format!("{} : {said}", printable(name))
    }

    /// Said when an edited file was not written back: it is kept here.
    pub fn edit_not_saved(self, name: &str) -> String {
        let said = self.choose(
            "not saved on the server; the copy is kept here",
            "non enregistré sur le serveur ; la copie est gardée ici",
            "no guardado en el servidor; la copia se conserva aquí",
        );
        format!("{} : {said}", printable(name))
    }

    /// Said over the terminal when `sudo` or `su` asks for a password and the
    /// vault holds one: whose it is, and the key that gives it.
    pub fn password_offer(self, asker: Asker, kept: &SecretId, key: &str) -> String {
        let who = match asker {
            Asker::Sudo => "sudo",
            Asker::Su => "su",
        };
        let (anywhere, account) = match kept {
            SecretId::Sudo(user) => (true, printable(user)),
            SecretId::Password(account) | SecretId::Kerberos(account) => {
                (false, printable(account))
            }
            SecretId::Passphrase(file) => (false, printable(&file.display().to_string())),
            SecretId::Inventory { account, .. } => (false, printable(account)),
        };
        let which = match (self, anywhere) {
            (Self::English, false) => format!("The kept password of {account}"),
            (Self::English, true) => {
                format!("The kept sudo password of {account}, for any server,")
            }
            (Self::French, false) => format!("Le mot de passe gardé de {account}"),
            (Self::French, true) => {
                format!("Le mot de passe sudo gardé de {account}, pour tout serveur,")
            }
            (Self::Spanish, false) => format!("la contraseña guardada de {account}"),
            (Self::Spanish, true) => {
                format!("la contraseña de sudo guardada de {account}, para cualquier servidor,")
            }
        };
        match self {
            Self::English => format!("{who} asks for a password. {which} can be filled in: {key}."),
            Self::French => {
                format!("{who} demande un mot de passe. {which} peut être rempli : {key}.")
            }
            Self::Spanish => {
                format!("{who} pide una contraseña. Se puede rellenar {which}: {key}.")
            }
        }
    }

    /// The line proposing to open the vault at the prompt of `sudo` or `su`.
    pub fn locked_offer(self, asker: Asker, key: &str) -> String {
        let who = match asker {
            Asker::Sudo => "sudo",
            Asker::Su => "su",
        };
        match self {
            Self::English => {
                format!("{who} asks for a password. The vault is locked; to open it: {key}.")
            }
            Self::French => format!(
                "{who} demande un mot de passe. Le coffre est verrouillé ; pour l’ouvrir : {key}."
            ),
            Self::Spanish => {
                format!("{who} pide una contraseña. El cofre está bloqueado; para abrirlo: {key}.")
            }
        }
    }

    /// The line saying that the open vault holds nothing for the prompt, and
    /// for which account it looked.
    pub fn nothing_kept(self, asker: Asker, account: &str) -> String {
        let who = match asker {
            Asker::Sudo => "sudo",
            Asker::Su => "su",
        };
        let account = printable(account);
        match self {
            Self::English => {
                format!("{who} asks for a password. The vault holds none for {account}.")
            }
            Self::French => {
                format!("{who} demande un mot de passe. Le coffre n’en garde aucun pour {account}.")
            }
            Self::Spanish => {
                format!("{who} pide una contraseña. El cofre no guarda ninguna para {account}.")
            }
        }
    }

    /// Where a server stands in a command run on several.
    pub fn group_status(self, status: &Status, asked: Option<&str>) -> String {
        match status {
            Status::Waiting => self.choose("waiting", "en attente", "en espera").to_owned(),
            Status::Running => self.choose("running", "en cours", "en curso").to_owned(),
            Status::Stopped => self
                .choose("not started", "non lancé", "no iniciado")
                .to_owned(),
            Status::Done { code: Some(0) } => {
                self.choose("done", "terminé", "terminado").to_owned()
            }
            Status::Done { code: Some(code) } => match self {
                Self::English => format!("ended with code {code}"),
                Self::French => format!("terminé avec le code {code}"),
                Self::Spanish => format!("terminó con el código {code}"),
            },
            Status::Done { code: None } => self
                .choose(
                    "ended by a signal",
                    "interrompu par un signal",
                    "terminó por una señal",
                )
                .to_owned(),
            Status::Failed(reason) => {
                let said = self.choose(
                    "could not run",
                    "n’a pas pu l’exécuter",
                    "no pudo ejecutarlo",
                );
                let why = printable(asked.unwrap_or(reason));
                // French alone puts a space, which does not break, before it.
                let colon = self.choose(":", "\u{a0}:", ":");
                format!("{said}{colon} {why}")
            }
        }
    }

    /// Said under the output of a server that wrote more than is kept.
    pub fn group_cut(self) -> String {
        self.choose(
            "… the output was cut here.",
            "… la sortie est coupée ici.",
            "… la salida se cortó aquí.",
        )
        .to_owned()
    }

    /// `count` files, with the word in the right number.
    fn files_count(self, count: usize) -> String {
        let word = match (self, count) {
            (Self::English, 1) => "file",
            (Self::English, _) => "files",
            (Self::French, 0 | 1) => "fichier",
            (Self::French, _) => "fichiers",
            (Self::Spanish, 1) => "archivo",
            (Self::Spanish, _) => "archivos",
        };
        format!("{count} {word}")
    }

    fn folders_count(self, count: usize) -> String {
        let word = match (self, count) {
            (Self::English, 1) => "folder",
            (Self::English, _) => "folders",
            (Self::French, 0 | 1) => "dossier",
            (Self::French, _) => "dossiers",
            (Self::Spanish, 1) => "carpeta",
            (Self::Spanish, _) => "carpetas",
        };
        format!("{count} {word}")
    }

    /// What is asked before a file of the server is removed.
    pub fn remove_confirm_file(self, name: &str) -> String {
        match self {
            Self::English => format!("Delete {name} from the server? This cannot be undone."),
            Self::French => format!("Supprimer {name} du serveur ? C’est sans retour."),
            Self::Spanish => format!("¿Eliminar {name} del servidor? No se puede deshacer."),
        }
    }

    /// What is asked before a folder of the server, and all it holds, is
    /// removed.
    pub fn remove_confirm(self, files: usize, folders: usize, bytes: u64, left: usize) -> String {
        if folders == 0 {
            // Files alone, which are not counted in bytes.
            let files = self.files_count(files);
            return match self {
                Self::English => format!("Delete {files} from the server? This cannot be undone."),
                Self::French => format!("Supprimer {files} du serveur ? C’est sans retour."),
                Self::Spanish => format!("¿Eliminar {files} del servidor? No se puede deshacer."),
            };
        }
        let (files, folders) = (self.files_count(files), self.folders_count(folders));
        let size = self.file_size(bytes);
        let stays = match (self, left) {
            (_, 0) => String::new(),
            (Self::English, left) => format!(" {left} could not be read and will stay."),
            (Self::French, left) => format!(" {left} n’ont pas pu être lus et resteront."),
            (Self::Spanish, left) => format!(" {left} no se pudieron leer y permanecerán."),
        };
        match self {
            Self::English => format!(
                "Delete {files} in {folders} ({size}) from the server? This cannot be undone.{stays}"
            ),
            Self::French => format!(
                "Supprimer {files} dans {folders} ({size}) du serveur ? C’est sans retour.{stays}"
            ),
            Self::Spanish => format!(
                "¿Eliminar {files} en {folders} ({size}) del servidor? No se puede deshacer.{stays}"
            ),
        }
    }

    /// How far a removal is.
    pub fn remove_progress(self, done: usize, total: usize) -> String {
        let of = self.choose("of", "sur", "de");
        match self {
            Self::English => format!("Deleting… {done} {of} {total}"),
            Self::French => format!("Suppression… {done} {of} {total}"),
            Self::Spanish => format!("Eliminando… {done} {of} {total}"),
        }
    }

    /// What a removal that went through says.
    pub fn remove_done(self, files: usize, folders: usize) -> String {
        let said = self.choose("Deleted", "Supprimé", "Eliminado");
        let colon = self.choose(":", " :", ":");
        let mut line = format!("{said}{colon} {}", self.files_count(files));
        if folders > 0 {
            line.push_str(&format!(", {}", self.folders_count(folders)));
        }
        line
    }

    /// What a removal that left something says, and the first reason.
    pub fn remove_partial(self, gone: usize, stayed: usize, reason: &str) -> String {
        let colon = self.choose(":", " :", ":");
        match self {
            Self::English => format!("{gone} deleted, {stayed} not deleted{colon} {reason}"),
            Self::French => format!("{gone} supprimés, {stayed} non supprimés{colon} {reason}"),
            Self::Spanish => format!("{gone} eliminados, {stayed} sin eliminar{colon} {reason}"),
        }
    }

    /// What a folder being counted says.
    pub fn tree_counting(self, found: u64) -> String {
        let found = usize::try_from(found).unwrap_or(usize::MAX);
        let files = self.files_count(found);
        match self {
            Self::English => format!("Counting… {files} found"),
            Self::French => format!("Comptage… {files} trouvés"),
            Self::Spanish => format!("Contando… {files} encontrados"),
        }
    }

    /// What a folder counted says before it is copied.
    pub fn tree_confirm(self, files: usize, folders: usize, bytes: u64, left_out: usize) -> String {
        let (files, folders) = (self.files_count(files), self.folders_count(folders));
        let size = self.file_size(bytes);
        let left = self.tree_left_out(left_out);
        match self {
            Self::English => format!("{files} in {folders}, {size}{left}"),
            Self::French => format!("{files} dans {folders}, {size}{left}"),
            Self::Spanish => format!("{files} en {folders}, {size}{left}"),
        }
    }

    /// What was left out of a folder, with its separator, or nothing.
    fn tree_left_out(self, left_out: usize) -> String {
        if left_out == 0 {
            return String::new();
        }
        let one = left_out == 1;
        match self {
            Self::English if one => " · 1 left out (link, device or name not kept)".to_owned(),
            Self::French if one => " · 1 écarté (lien, périphérique ou nom non gardé)".to_owned(),
            Self::Spanish if one => {
                " · 1 omitido (enlace, dispositivo o nombre no admitido)".to_owned()
            }
            Self::English => format!(" · {left_out} left out (links, devices, names not kept)"),
            Self::French => {
                format!(" · {left_out} écartés (liens, périphériques, noms non gardés)")
            }
            Self::Spanish => {
                format!(" · {left_out} omitidos (enlaces, dispositivos, nombres no admitidos)")
            }
        }
    }

    /// How far a folder is.
    pub fn tree_progress(self, done: usize, total: usize, bytes: u64, bytes_total: u64) -> String {
        let of = self.choose("of", "sur", "de");
        let files = self.choose("files", "fichiers", "archivos");
        let (bytes, bytes_total) = (self.file_size(bytes), self.file_size(bytes_total));
        format!("{done} {of} {total} {files} · {bytes} {of} {bytes_total}")
    }

    /// What a folder copied says.
    pub fn tree_done(self, copied: usize, skipped: usize, bytes: u64, left_out: usize) -> String {
        let done = self.choose("Done", "Terminé", "Terminado");
        let files = self.files_count(copied);
        let size = self.file_size(bytes);
        let colon = self.choose(":", " :", ":");
        let mut said = format!("{done}{colon} {files}, {size}");
        if skipped > 0 {
            let word = self.choose("skipped", "ignorés", "omitidos");
            said.push_str(&format!(", {skipped} {word}"));
        }
        if left_out > 0 {
            said.push_str(&self.tree_left_out(left_out).replacen(" · ", ", ", 1));
        }
        said
    }

    /// What a folder copied in part says, and the first reason.
    pub fn tree_partial(self, copied: usize, failed: usize, reason: &str) -> String {
        let files = self.files_count(copied);
        let colon = self.choose(":", " :", ":");
        match self {
            Self::English => format!("{files} copied, {failed} not copied{colon} {reason}"),
            Self::French => format!("{files} copiés, {failed} non copiés{colon} {reason}"),
            Self::Spanish => format!("{files} copiados, {failed} sin copiar{colon} {reason}"),
        }
    }

    /// What each way of replacing a file of a server costs, or that it cannot
    /// work.
    pub fn transfer_costs(self, by_rename: bool, in_place: bool) -> Vec<String> {
        let renaming = if by_rename {
            self.choose(
                "By renaming, the new file takes its place at once. The owner, access lists and other names of the old one are lost, and a link becomes a file.",
                "Par renommage, le nouveau fichier prend sa place d’un coup. Le propriétaire, les ACL et les autres noms de l’ancien sont perdus, et un lien devient un fichier.",
                "Renombrando, el archivo nuevo ocupa su lugar de una vez. Se pierden el propietario, las ACL y los otros nombres del anterior, y un enlace pasa a ser un archivo.",
            )
        } else {
            self.choose(
                "Replacing by renaming cannot be done here.",
                "Le remplacement par renommage est impossible ici.",
                "Aquí no se puede reemplazar renombrando.",
            )
        };
        let over = if in_place {
            self.choose(
                "Written over, the file keeps all it is, and a link is followed. Interrupted, it is left not whole.",
                "Écrit sur place, le fichier garde tout ce qu’il est, et un lien est suivi. Interrompu, il reste incomplet.",
                "Sobrescrito, el archivo conserva todo lo que es y los enlaces se siguen. Si se interrumpe, queda incompleto.",
            )
        } else {
            self.choose(
                "Writing over it cannot be done here.",
                "L’écriture sur place est impossible ici.",
                "Aquí no se puede sobrescribir.",
            )
        };
        vec![renaming.to_owned(), over.to_owned()]
    }

    /// Why a transfer did not arrive.
    pub fn transfer_failure(self, error: &TransferError) -> String {
        match error {
            TransferError::Fetch(error) => self.fetch_failure(error),
            TransferError::Send(error) => self.upload_failure(error),
            TransferError::Folder(error) => self.folder_failure(error),
            TransferError::Remove(RemoveError::Server(error)) => self.server_failure(error),
            TransferError::Remove(RemoveError::Name) => self
                .choose(
                    "This is no path that may be deleted.",
                    "Ce n’est pas un chemin qui puisse être supprimé.",
                    "Esta no es una ruta que se pueda eliminar.",
                )
                .to_owned(),
            TransferError::Count(reason) => {
                let said = self.choose(
                    "The folder could not be read here",
                    "Le dossier n’a pas pu être lu ici",
                    "No se pudo leer la carpeta aquí",
                );
                let colon = self.choose(":", " :", ":");
                format!("{said}{colon} {}.", printable(reason))
            }
            TransferError::TooLarge => self
                .choose(
                    "This folder holds too much to be copied whole: nothing was copied.",
                    "Ce dossier contient trop pour être copié en entier : rien n’a été copié.",
                    "Esta carpeta contiene demasiado para copiarla entera: no se copió nada.",
                )
                .to_owned(),
        }
    }

    fn folder_failure(self, error: &FolderError) -> String {
        let said = match error {
            FolderError::Server(error) => return self.server_failure(error),
            FolderError::Disk(reason) => {
                let said = self.choose(
                    "This disk refused",
                    "Ce disque a refusé",
                    "Este disco lo rechazó",
                );
                let colon = self.choose(":", " :", ":");
                return format!("{said}{colon} {}.", printable(reason));
            }
            FolderError::NotAFolder => self.choose(
                "Something that is not a folder bears the name of a folder.",
                "Quelque chose qui n’est pas un dossier porte le nom d’un dossier.",
                "Algo que no es una carpeta tiene el nombre de una carpeta.",
            ),
            FolderError::Name => self.choose(
                "No folder may bear this name.",
                "Aucun dossier ne peut porter ce nom.",
                "Ninguna carpeta puede tener este nombre.",
            ),
            FolderError::Taken => self.choose(
                "Something already bears that name.",
                "Quelque chose porte déjà ce nom.",
                "Algo ya tiene ese nombre.",
            ),
        };
        said.to_owned()
    }

    fn fetch_failure(self, error: &FetchError) -> String {
        let said = match error {
            FetchError::Server(error) => return self.server_failure(error),
            FetchError::Disk(reason) => {
                let said = self.choose(
                    "This disk refused",
                    "Ce disque a refusé",
                    "Este disco lo rechazó",
                );
                let colon = self.choose(":", " :", ":");
                return format!("{said}{colon} {}.", printable(reason));
            }
            FetchError::NotAFile => return self.not_a_file(),
            FetchError::Name => self.choose(
                "This disk takes no such name.",
                "Ce disque ne prend pas ce nom.",
                "Este disco no admite ese nombre.",
            ),
            FetchError::Taken => return self.every_name_taken(),
            FetchError::Shorter => return self.shorter(),
            FetchError::Partial => return self.text(Text::TransferPartial).to_owned(),
            FetchError::Mismatch => return self.text(Text::TransferMismatch).to_owned(),
            FetchError::Stopped => return self.text(Text::TransferStopped).to_owned(),
        };
        said.to_owned()
    }

    fn upload_failure(self, error: &UploadError) -> String {
        let said = match error {
            UploadError::Server(error) => return self.server_failure(error),
            UploadError::Local(reason) => {
                let said = self.choose(
                    "The file could not be read here",
                    "Le fichier n’a pas pu être lu ici",
                    "No se pudo leer el archivo aquí",
                );
                let colon = self.choose(":", " :", ":");
                return format!("{said}{colon} {}.", printable(reason));
            }
            UploadError::Incomplete(why) => {
                let half = self.choose(
                    "The file on the server is not whole.",
                    "Le fichier du serveur est incomplet.",
                    "El archivo del servidor está incompleto.",
                );
                return format!("{half} {}", self.upload_failure(why));
            }
            UploadError::NotAFile => return self.not_a_file(),
            UploadError::Name => self.choose(
                "The server takes no such name.",
                "Le serveur ne prend pas ce nom.",
                "El servidor no admite ese nombre.",
            ),
            UploadError::Taken(_) => return self.every_name_taken(),
            UploadError::Stale(_) => return self.text(Text::TransferChanged).to_owned(),
            UploadError::Shorter => return self.shorter(),
            UploadError::Changed => self.choose(
                "The file changed meanwhile: nothing was put in place.",
                "Le fichier a changé entre-temps : rien n’a été mis en place.",
                "El archivo cambió entretanto: no se colocó nada.",
            ),
            UploadError::Partial => return self.text(Text::TransferPartial).to_owned(),
            UploadError::Mismatch => return self.text(Text::TransferMismatch).to_owned(),
            UploadError::Stopped => return self.text(Text::TransferStopped).to_owned(),
        };
        said.to_owned()
    }

    fn server_failure(self, error: &FilesError) -> String {
        let said = match error {
            FilesError::Unavailable => self.choose(
                "The server gives no further access to its files.",
                "Le serveur ne donne pas d’autre accès à ses fichiers.",
                "El servidor no da otro acceso a sus archivos.",
            ),
            FilesError::Missing => self.choose(
                "Not found on the server.",
                "Introuvable sur le serveur.",
                "No se encuentra en el servidor.",
            ),
            FilesError::Denied => self.choose(
                "Access denied by the server.",
                "Accès refusé par le serveur.",
                "Acceso denegado por el servidor.",
            ),
            FilesError::Refused(reason) => {
                let said = self.choose(
                    "Refused by the server",
                    "Refusé par le serveur",
                    "Rechazado por el servidor",
                );
                let reason = printable(reason);
                return if reason.is_empty() {
                    format!("{said}.")
                } else {
                    format!("{said} ({reason}).")
                };
            }
            FilesError::Lost => self.choose(
                "The server stopped answering.",
                "Le serveur ne répond plus.",
                "El servidor dejó de responder.",
            ),
            FilesError::Unreadable(_) => self.choose(
                "The answer of the server cannot be read.",
                "La réponse du serveur est illisible.",
                "No se puede leer la respuesta del servidor.",
            ),
        };
        said.to_owned()
    }

    fn not_a_file(self) -> String {
        self.choose(
            "This is not a file: only files are transferred.",
            "Ce n’est pas un fichier : seuls les fichiers sont transférés.",
            "No es un archivo: solo se transfieren archivos.",
        )
        .to_owned()
    }

    fn every_name_taken(self) -> String {
        self.choose(
            "Every numbered name is taken.",
            "Tous les noms numérotés sont pris.",
            "Todos los nombres numerados están ocupados.",
        )
        .to_owned()
    }

    fn shorter(self) -> String {
        self.choose(
            "The file ended before its size: nothing of it is kept.",
            "Le fichier s’est arrêté avant sa taille : rien n’en est gardé.",
            "El archivo terminó antes de su tamaño: no se conserva nada.",
        )
        .to_owned()
    }

    /// How many names of a folder were left out of its list.
    pub fn files_left_out(self, count: usize) -> String {
        if count == 1 {
            return self
                .choose(
                    "1 name no file may bear was left out.",
                    "1 nom qu’aucun fichier ne peut porter a été écarté.",
                    "Se ha omitido 1 nombre que ningún archivo puede tener.",
                )
                .to_owned();
        }
        self.choose(
            format!("{count} names no file may bear were left out."),
            format!("{count} noms qu’aucun fichier ne peut porter ont été écartés."),
            format!("Se han omitido {count} nombres que ningún archivo puede tener."),
        )
    }

    /// The parts of the summary of a machine, in the order shown.
    pub fn summary(self, summary: &Summary) -> Vec<String> {
        // Where a comma parts the units from what follows.
        let comma = |text: String| match self {
            Self::English => text,
            Self::French | Self::Spanish => text.replace('.', ","),
        };
        let size = |kibibytes: u64| {
            // Rounded to a tenth of a gibibyte.
            let tenths = (kibibytes * 10 + (1 << 19)) >> 20;
            comma(format!("{}.{}", tenths / 10, tenths % 10))
        };
        let mut parts = vec![summary.system.clone()];
        if let Some(uptime) = summary.uptime {
            let minutes = uptime.as_secs() / 60;
            let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
            let day = self.choose("d", "j", "d");
            let said = match (days, hours) {
                (0, 0) => format!("{minutes} min"),
                (0, _) => format!("{hours} h {minutes} min"),
                _ => format!("{days} {day} {hours} h"),
            };
            parts.push(self.choose(
                format!("up {said}"),
                format!("allumé depuis {said}"),
                format!("encendido {said}"),
            ));
        }
        if let Some(load) = summary.load {
            let said = load
                .map(|value| comma(format!("{}.{:02}", value / 100, value % 100)))
                .join(" ");
            let processors = summary.cpus.map_or_else(String::new, |count| {
                let several = if count == 1 { "" } else { "s" };
                let processors = if count == 1 { "" } else { "es" };
                self.choose(
                    format!(" ({count} CPU{several})"),
                    format!(" ({count} processeur{several})"),
                    format!(" ({count} procesador{processors})"),
                )
            });
            parts.push(self.choose(
                format!("load {said}{processors}"),
                format!("charge {said}{processors}"),
                format!("carga {said}{processors}"),
            ));
        }
        if let Some(Used { total, percent, .. }) = summary.memory {
            let total = size(total);
            parts.push(self.choose(
                format!("memory {percent}% of {total} GB"),
                format!("mémoire {percent} % de {total} Go"),
                format!("memoria {percent} % de {total} GB"),
            ));
        }
        if let Some(Used { total, percent, .. }) = summary.disk {
            let total = size(total);
            parts.push(self.choose(
                format!("/ {percent}% of {total} GB"),
                format!("/ à {percent} % de {total} Go"),
                format!("/ al {percent} % de {total} GB"),
            ));
        }
        parts
    }

    /// Says how many lines of a command are not shown.
    pub fn more_lines(self, count: usize) -> String {
        let one = count == 1;
        self.choose(
            format!("{count} more line{}", if one { "" } else { "s" }),
            format!("{count} ligne{} de plus", if one { "" } else { "s" }),
            format!("{count} línea{} más", if one { "" } else { "s" }),
        )
    }

    /// Asks how several servers open.
    pub fn open_group_title(self, name: Option<&str>, servers: usize) -> String {
        let Some(name) = name.map(printable) else {
            return self.choose(
                format!("Open the {servers} selected servers?"),
                format!("Ouvrir les {servers} serveurs sélectionnés ?"),
                format!("¿Abrir los {servers} servidores seleccionados?"),
            );
        };
        self.choose(
            format!("Open every server of {name}?"),
            format!("Ouvrir tous les serveurs de « {name} » ?"),
            format!("¿Abrir todos los servidores de «{name}»?"),
        )
    }

    /// What each answer does.
    pub fn open_group_body(self, servers: usize, tabs: usize) -> String {
        let one = tabs == 1;
        self.choose(
            format!(
                "{servers} servers: in panes, they share {tabs} new tab{}; otherwise each has its own.",
                if one { "" } else { "s" }
            ),
            format!(
                "{servers} serveurs : groupés en panneaux, ils se partagent {tabs} {} ; sinon chacun a le sien.",
                if one {
                    "nouvel onglet"
                } else {
                    "nouveaux onglets"
                }
            ),
            format!(
                "{servers} servidores: agrupados en paneles, comparten {tabs} {}; si no, cada uno tiene la suya.",
                if one {
                    "pestaña nueva"
                } else {
                    "pestañas nuevas"
                }
            ),
        )
    }

    /// Says that a group is too large to be opened at once.
    pub fn too_many_to_open(self, servers: usize, most: usize) -> String {
        self.choose(
            format!("{servers} servers are too many to open at once: {most} at most. Narrow them with a folder or a tag."),
            format!("{servers} serveurs, c’est trop pour une seule ouverture : {most} au plus. Réduisez avec un dossier ou un tag."),
            format!("{servers} servidores son demasiados para abrirlos a la vez: {most} como máximo. Redúzcalos con una carpeta o una etiqueta."),
        )
    }

    /// How many servers a folder holds.
    pub fn server_count(self, count: usize) -> String {
        let one = count == 1;
        self.choose(
            format!("{count} server{}", if one { "" } else { "s" }),
            format!("{count} serveur{}", if count < 2 { "" } else { "s" }),
            format!("{count} servidor{}", if one { "" } else { "es" }),
        )
    }

    /// How many settings of a page are set there, not inherited.
    pub fn set_here(self, count: usize) -> String {
        let one = count == 1;
        self.choose(
            format!("{count} setting{} set here", if one { "" } else { "s" }),
            format!(
                "{count} réglage{} défini{} ici",
                if count < 2 { "" } else { "s" },
                if count < 2 { "" } else { "s" }
            ),
            format!(
                "{count} ajuste{} propio{}",
                if one { "" } else { "s" },
                if one { "" } else { "s" }
            ),
        )
    }

    /// Erases the password of one account among several.
    pub fn erase_for(self, account: &str) -> String {
        self.choose(
            format!("Erase that of {account}"),
            format!("Effacer celui de {account}"),
            format!("Borrar la de {account}"),
        )
    }

    /// How many passwords the open vault holds.
    pub fn vault_holds(self, count: usize) -> String {
        let one = count == 1;
        self.choose(
            format!("open · {count} password{}", if one { "" } else { "s" }),
            format!(
                "ouvert · {count} mot{0} de passe",
                if count < 2 { "" } else { "s" }
            ),
            format!("abierto · {count} contraseña{}", if one { "" } else { "s" }),
        )
    }

    /// How many tabs a workspace opens.
    pub fn tab_count(self, count: usize) -> String {
        let one = count == 1;
        self.choose(
            format!("{count} tab{}", if one { "" } else { "s" }),
            format!("{count} onglet{}", if count < 2 { "" } else { "s" }),
            format!("{count} pestaña{}", if one { "" } else { "s" }),
        )
    }

    /// Says how long the ticket has left, such as `9 h`.
    pub fn ticket_left(self, left: &str) -> String {
        self.choose(
            format!("Kerberos ticket: {left} left"),
            format!("Ticket Kerberos : encore {left}"),
            format!("Ticket Kerberos: quedan {left}"),
        )
    }

    /// Offers to start from the files of another version, kept in the folder
    /// named `from`.
    pub fn copy_data_title(self, from: &str) -> String {
        let from = printable(from);
        self.choose(
            format!("Start from your files of {from}?"),
            format!("Partir de vos fichiers de {from} ?"),
            format!("¿Partir de sus archivos de {from}?"),
        )
    }

    /// What copying them does.
    pub fn copy_data_explained(self, from: &str) -> String {
        let from = printable(from);
        self.choose(
            format!("Inventory, settings, workspaces, snippets, tunnels, recorded keys and vault are copied into the folder of this version. Those of {from} stay as they are, and later changes do not travel from one to the other. The application then starts again."),
            format!("Inventaire, réglages, espaces de travail, snippets, tunnels, clés enregistrées et coffre sont copiés dans le dossier de cette version. Ceux de {from} restent tels quels, et les changements suivants ne passent pas de l’un à l’autre. L’application redémarre ensuite."),
            format!("El inventario, los ajustes, los espacios de trabajo, los fragmentos, los túneles, las claves registradas y el cofre se copian en la carpeta de esta versión. Los de {from} se quedan como están, y los cambios posteriores no pasan de uno a otro. Después la aplicación se reinicia."),
        )
    }

    /// How many words are highlighted.
    pub fn highlighted_count(self, count: usize) -> String {
        match count {
            0 => self.choose("None", "Aucun", "Ninguna").to_owned(),
            1 => self.choose("1 word", "1 mot", "1 palabra").to_owned(),
            n => self.choose(
                format!("{n} words"),
                format!("{n} mots"),
                format!("{n} palabras"),
            ),
        }
    }

    /// Says why the files could not be copied.
    pub fn copy_failed(self, reason: &str) -> String {
        let reason = printable(reason);
        self.choose(
            format!("The files were not copied: {reason}"),
            format!("Les fichiers n’ont pas été copiés : {reason}"),
            format!("Los archivos no se copiaron: {reason}"),
        )
    }

    /// The first line of a report of diagnosis.
    pub fn diagnosis_title(self, version: &str) -> String {
        self.choose(
            format!("SGKterm {version}: diagnosis of a connection"),
            format!("SGKterm {version} : diagnostic d’une connexion"),
            format!("SGKterm {version}: diagnóstico de una conexión"),
        )
    }

    /// Says that nothing stood in the way of a connection diagnosed.
    pub fn diagnosis_succeeded(self) -> String {
        self.choose(
            "The account opens: nothing stands in the way of this connection.",
            "Le compte s’ouvre : rien n’empêche cette connexion.",
            "La cuenta se abre: nada impide esta conexión.",
        )
        .to_owned()
    }

    /// The name of a way of signing in.
    fn method_name(self, method: Method) -> &'static str {
        match method {
            Method::Kerberos => "Kerberos",
            Method::PublicKey => self.choose("Key", "Clé", "Clave"),
            Method::KeyboardInteractive => self.choose(
                "Questions of the server",
                "Questions du serveur",
                "Preguntas del servidor",
            ),
            Method::Password => self.choose("Password", "Mot de passe", "Contraseña"),
        }
    }

    /// Tells a step of a connection being diagnosed.
    pub fn diagnosis_step(self, step: &Step) -> String {
        let named = |methods: &[Method]| {
            methods
                .iter()
                .map(|&method| self.method_name(method))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match step {
            Step::Target {
                server,
                user,
                methods,
            } => {
                let (server, user) = (printable(server), printable(user));
                let methods = named(methods);
                self.choose(
                    format!("Server {server}, account {user}. To be tried: {methods}."),
                    format!("Serveur {server}, compte {user}. À essayer : {methods}."),
                    format!("Servidor {server}, cuenta {user}. Se probará: {methods}."),
                )
            }
            Step::Resolved { addresses } => {
                let addresses = printable(&addresses.join(", "));
                self.choose(
                    format!("The name leads to {addresses}."),
                    format!("Le nom mène à {addresses}."),
                    format!("El nombre lleva a {addresses}."),
                )
            }
            Step::Reached { millis } => self.choose(
                format!("The server answers, in {millis} ms."),
                format!("Le serveur répond, en {millis} ms."),
                format!("El servidor responde, en {millis} ms."),
            ),
            Step::HostKey {
                algorithm,
                fingerprint,
                source,
            } => {
                let (algorithm, fingerprint) = (printable(algorithm), printable(fingerprint));
                let why = match source {
                    KeySource::Recorded => self.choose(
                        "recorded in the known hosts",
                        "enregistrée dans les hôtes connus",
                        "registrada en los equipos conocidos",
                    ),
                    KeySource::Directory => self.choose(
                        "recorded by the directory",
                        "enregistrée par l’annuaire",
                        "registrada por el directorio",
                    ),
                    KeySource::Accepted => self.choose(
                        "accepted just now",
                        "acceptée à l’instant",
                        "aceptada ahora mismo",
                    ),
                };
                self.choose(
                    format!("Key of the server, {algorithm} {fingerprint}: {why}."),
                    format!("Clé du serveur, {algorithm} {fingerprint} : {why}."),
                    format!("Clave del servidor, {algorithm} {fingerprint}: {why}."),
                )
            }
            Step::Offered { methods } => {
                let methods = printable(&methods.join(", "));
                self.choose(
                    format!("The server offers: {methods}."),
                    format!("Le serveur propose : {methods}."),
                    format!("El servidor ofrece: {methods}."),
                )
            }
            Step::Trying { method } => {
                let method = self.method_name(*method);
                self.choose(
                    format!("Trying: {method}."),
                    format!("Essai : {method}."),
                    format!("Probando: {method}."),
                )
            }
            Step::Agent { socket: None, .. } => self
                .choose(
                    "No SSH agent is asked.",
                    "Aucun agent SSH n’est interrogé.",
                    "No se consulta ningún agente SSH.",
                )
                .to_owned(),
            Step::Agent {
                socket: Some(socket),
                keys,
            } => {
                let socket = printable(&socket.display().to_string());
                match keys {
                    Some(count) => self.choose(
                        format!("SSH agent {socket}: {count} key(s)."),
                        format!("Agent SSH {socket} : {count} clé(s)."),
                        format!("Agente SSH {socket}: {count} clave(s)."),
                    ),
                    None => self.choose(
                        format!("SSH agent {socket}: no answer; the key files are used."),
                        format!(
                            "Agent SSH {socket} : pas de réponse ; les fichiers de clés servent."
                        ),
                        format!(
                            "Agente SSH {socket}: sin respuesta; se usan los archivos de clave."
                        ),
                    ),
                }
            }
            Step::Key {
                algorithm,
                fingerprint,
                place,
            } => {
                let (algorithm, fingerprint) = (printable(algorithm), printable(fingerprint));
                let from = match place {
                    KeyPlace::Agent => self
                        .choose("from the agent", "par l’agent", "del agente")
                        .to_owned(),
                    KeyPlace::File(file) => {
                        let file = printable(&file.display().to_string());
                        self.choose(
                            format!("from the file {file}"),
                            format!("tirée du fichier {file}"),
                            format!("del archivo {file}"),
                        )
                    }
                };
                self.choose(
                    format!("Key offered, {algorithm} {fingerprint}, {from}."),
                    format!("Clé présentée, {algorithm} {fingerprint}, {from}."),
                    format!("Clave presentada, {algorithm} {fingerprint}, {from}."),
                )
            }
            Step::Refused { method } => {
                let method = self.method_name(*method);
                self.choose(
                    format!("{method}: not accepted."),
                    format!("{method} : pas accepté."),
                    format!("{method}: no aceptado."),
                )
            }
            Step::Partial { method } => {
                let method = self.method_name(*method);
                self.choose(
                    format!("{method}: accepted, and another method is asked for too."),
                    format!("{method} : accepté, une autre méthode est demandée en plus."),
                    format!("{method}: aceptado, y se pide además otro método."),
                )
            }
            Step::Opened { method: None } => self
                .choose(
                    "The account opens without anything being asked.",
                    "Le compte s’ouvre sans que rien soit demandé.",
                    "La cuenta se abre sin que se pida nada.",
                )
                .to_owned(),
            Step::Opened {
                method: Some(method),
            } => {
                let method = self.method_name(*method);
                self.choose(
                    format!("{method}: the account is open."),
                    format!("{method} : le compte est ouvert."),
                    format!("{method}: la cuenta está abierta."),
                )
            }
        }
    }

    /// Says why the file of the organisation was left alone.
    pub fn organisation_unreadable(self, error: &LoadError) -> String {
        let reason = match error {
            LoadError::Unreadable(reason) | LoadError::Damaged(reason) => printable(reason),
            LoadError::Newer => self
                .choose(
                    "it comes from a newer version",
                    "il vient d’une version plus récente",
                    "proviene de una versión más reciente",
                )
                .to_owned(),
        };
        self.choose(
            format!("organisation.toml cannot be read and is left as it is: {reason}"),
            format!("organisation.toml est illisible et reste tel quel : {reason}"),
            format!("organisation.toml no se puede leer y se deja como está: {reason}"),
        )
    }

    /// Says what applies when a setting is left to be inherited.
    pub fn if_empty(self, value: &str, origin: SettingOrigin, catalog: &Catalog) -> String {
        let value = printable(value);
        let origin = self.origin(origin, catalog);
        self.choose(
            format!("If empty: {value} ({origin})"),
            format!("Si vide : {value} ({origin})"),
            format!("Si está vacío: {value} ({origin})"),
        )
    }

    /// Adds how to ask for nothing at all.
    pub fn or_none(self, hint: &str) -> String {
        self.choose(
            format!("{hint}. “none” for none."),
            format!("{hint}. « none » pour aucun."),
            format!("{hint}. «none» para ninguno."),
        )
    }

    /// Where a setting comes from.
    pub fn origin(self, origin: SettingOrigin, catalog: &Catalog) -> String {
        match origin {
            SettingOrigin::Server => self
                .choose("this server", "ce serveur", "este servidor")
                .to_owned(),
            SettingOrigin::Folder(folder) => {
                let name = match folder {
                    FolderId::UNSORTED => self.text(Text::Unsorted).to_owned(),
                    folder => catalog.path(folder),
                };
                self.folder_origin(&name)
            }
            SettingOrigin::Identity => self
                .choose("the identity", "l’identité", "la identidad")
                .to_owned(),
            SettingOrigin::SshConfig => "ssh_config".to_owned(),
            SettingOrigin::Application => self
                .choose("usual value", "valeur usuelle", "valor habitual")
                .to_owned(),
        }
    }

    /// A setting coming from a folder.
    pub fn folder_origin(self, path: &str) -> String {
        let path = printable(path);
        self.choose(
            format!("folder {path}"),
            format!("dossier {path}"),
            format!("carpeta {path}"),
        )
    }

    /// A setting as it applies, and where it comes from.
    pub fn applied_line(
        self,
        label: Text,
        value: &str,
        origin: SettingOrigin,
        catalog: &Catalog,
    ) -> String {
        let origin = self.origin(origin, catalog);
        let line = self.labelled(label, value);
        format!("{line} ({origin})")
    }

    fn nothing(self) -> &'static str {
        self.choose("none", "aucun", "ninguno")
    }

    /// The jump hosts of a route.
    pub fn jumps(self, jumps: &[String]) -> String {
        if jumps.is_empty() {
            return self.nothing().to_owned();
        }
        printable(&jumps.join(", "))
    }

    /// The key files offered first.
    pub fn key_files(self, files: Option<&str>) -> String {
        files.map_or_else(|| self.nothing().to_owned(), printable)
    }

    fn group(self, group: MethodGroup) -> &'static str {
        match group {
            MethodGroup::Kerberos => "Kerberos",
            MethodGroup::Keys => self.choose("Keys", "Clés", "Claves"),
            MethodGroup::Password => self.text(Text::PasswordKind),
        }
    }

    /// Ways of signing in, in order.
    pub fn order(self, groups: &[MethodGroup]) -> String {
        let names: Vec<&str> = groups.iter().map(|&group| self.group(group)).collect();
        names.join(" → ")
    }

    /// The methods of a session, as the user orders them.
    pub fn methods(self, methods: &[Method]) -> String {
        let groups = ordered_groups(methods);
        if groups.is_empty() {
            return self.nothing().to_owned();
        }
        self.order(&groups)
    }

    /// Which servers receive the ticket.
    pub fn delegation(self, delegation: Delegation) -> &'static str {
        match delegation {
            Delegation::Never => self.choose("Never", "Jamais", "Nunca"),
            Delegation::IfTrusted => self.choose(
                "Trusted servers",
                "Serveurs sûrs",
                "Servidores de confianza",
            ),
            Delegation::Always => self.choose("Always", "Toujours", "Siempre"),
        }
    }

    /// What a colour of the palette is used for, as programs ask for it by its
    /// number.
    pub fn palette_use(self, index: usize) -> String {
        const USES: [(&str, &str, &str); 8] = [
            (
                "dim text, the background of some bars",
                "texte discret, fond de certaines barres",
                "texto tenue, fondo de algunas barras",
            ),
            (
                "errors, removed lines",
                "erreurs, lignes supprimées",
                "errores, líneas eliminadas",
            ),
            (
                "success, added lines",
                "succès, lignes ajoutées",
                "éxito, líneas añadidas",
            ),
            (
                "warnings, changes",
                "avertissements, modifications",
                "avisos, cambios",
            ),
            (
                "folders, links, commands",
                "dossiers, liens, commandes",
                "carpetas, enlaces, comandos",
            ),
            (
                "special files, highlights",
                "fichiers spéciaux, mises en avant",
                "archivos especiales, resaltados",
            ),
            (
                "symbolic links, information",
                "liens symboliques, informations",
                "enlaces simbólicos, información",
            ),
            ("ordinary text", "texte ordinaire", "texto ordinario"),
        ];
        let (english, french, spanish) = USES[index % 8];
        let used = self.choose(english, french, spanish);
        if index < 8 {
            let prefix = self.choose("Used for", "Sert à", "Sirve para");
            format!("{prefix} {used}.")
        } else {
            let prefix = self.choose(
                "The brighter variant, for the same uses:",
                "La variante vive, pour les mêmes usages :",
                "La variante viva, para los mismos usos:",
            );
            format!("{prefix} {used}.")
        }
    }

    /// The name proposed for the copy of a shipped theme that is customised.
    pub fn customised(self, name: &str) -> String {
        let suffix = self.choose("custom", "personnalisé", "personalizado");
        format!("{name} {suffix}")
    }

    /// Labels a colour of the palette of a theme.
    pub fn palette_colour(self, index: usize) -> String {
        const NAMES: [(&str, &str, &str); 8] = [
            ("black", "noir", "negro"),
            ("red", "rouge", "rojo"),
            ("green", "vert", "verde"),
            ("yellow", "jaune", "amarillo"),
            ("blue", "bleu", "azul"),
            ("magenta", "magenta", "magenta"),
            ("cyan", "cyan", "cian"),
            ("white", "blanc", "blanco"),
        ];
        let (english, french, spanish) = NAMES[index % 8];
        let name = self.choose(english, french, spanish);
        let bright = self.choose("bright", "clair", "brillante");
        if index < 8 {
            format!("{index} · {name}")
        } else {
            format!("{index} · {name} ({bright})")
        }
    }

    /// The name of an alert colour, or of having none.
    pub fn colour(self, colour: Option<AlertColour>) -> &'static str {
        match colour {
            None | Some(AlertColour::Off) => self.choose("None", "Aucune", "Ninguno"),
            Some(AlertColour::Red) => self.choose("Red", "Rouge", "Rojo"),
            Some(AlertColour::Orange) => self.choose("Orange", "Orange", "Naranja"),
            Some(AlertColour::Yellow) => self.choose("Yellow", "Jaune", "Amarillo"),
            Some(AlertColour::Green) => self.choose("Green", "Vert", "Verde"),
            Some(AlertColour::Blue) => self.choose("Blue", "Bleu", "Azul"),
            Some(AlertColour::Violet) => self.choose("Violet", "Violet", "Violeta"),
        }
    }

    /// What is written on a warning.
    pub fn alert_label(self, label: &AlertLabel) -> String {
        match label {
            AlertLabel::Folder(name) | AlertLabel::Server(name) | AlertLabel::Identity(name) => {
                printable(name)
            }
            AlertLabel::Unsorted => self.text(Text::Unsorted).to_owned(),
        }
    }

    /// Says that the identity a server opens with by default cannot serve.
    pub fn identity_missing(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("The default identity “{name}” is gone or is single use: the usual settings apply."),
            format!("L’identité par défaut « {name} » n’existe plus ou est à usage unique : les réglages habituels s’appliquent."),
            format!("La identidad por defecto «{name}» ya no existe o es de un solo uso: se aplican los ajustes habituales."),
        )
    }

    /// The name of the copy of a server.
    pub fn copy_of(self, name: &str) -> String {
        let suffix = self.choose("copy", "copie", "copia");
        format!("{name} {suffix}")
    }

    /// Warns that the identities of a server are not in its copy.
    pub fn identities_not_copied(self, names: &[String]) -> String {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let listed = self.listed(&names);
        if names.len() == 1 {
            self.choose(
                format!("The identity {listed} of this server is not duplicated."),
                format!("L'identité {listed} de ce serveur n'est pas dupliquée."),
                format!("La identidad {listed} de este servidor no se duplica."),
            )
        } else {
            self.choose(
                format!("The identities of this server ({listed}) are not duplicated."),
                format!("Les identités de ce serveur ({listed}) ne sont pas dupliquées."),
                format!("Las identidades de este servidor ({listed}) no se duplican."),
            )
        }
    }

    /// Says that the SSH configuration places a server.
    pub fn linked_to(self, link: &str) -> String {
        let link = printable(link);
        self.choose(
            format!("Linked to “{link}” of the SSH configuration."),
            format!("Lié à « {link} » de la configuration SSH."),
            format!("Enlazado con «{link}» de la configuración SSH."),
        )
    }

    /// Names, the first of a long list only.
    pub fn listed(self, names: &[&str]) -> String {
        const SHOWN: usize = 8;
        let mut listed = printable(&names[..names.len().min(SHOWN)].join(", "));
        if names.len() > SHOWN {
            listed = format!("{listed} (+{})", names.len() - SHOWN);
        }
        listed
    }

    /// Asks before removing servers, saying how many chosen ones stay.
    pub fn delete_servers(self, names: &[&str], kept: usize) -> String {
        let listed = self.listed(names);
        let mut asked = self.choose(
            format!("Delete {listed}? This cannot be undone."),
            format!("Supprimer {listed} ? C’est définitif."),
            format!("¿Eliminar {listed}? No se puede deshacer."),
        );
        if kept > 0 {
            asked.push(' ');
            asked.push_str(&self.choose(
                format!("Discovered servers stay: {kept}."),
                format!("Les serveurs découverts restent : {kept}."),
                format!("Los servidores descubiertos se quedan: {kept}."),
            ));
        }
        asked
    }

    /// The title of what is taken from a file.
    pub fn import_from(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Import from {name}"),
            format!("Importer depuis {name}"),
            format!("Importar de {name}"),
        )
    }

    /// How many a box stands for, and how many of them are already there.
    pub fn already_there(self, all: usize, already: usize) -> String {
        self.choose(
            format!("{all} · {already} already there"),
            format!("{all} · {already} déjà là"),
            format!(
                "{all} · {already} ya {}",
                if already == 1 { "existe" } else { "existen" }
            ),
        )
    }

    /// How many are taken of all there are.
    pub fn of_all(self, kept: usize, all: usize) -> String {
        self.choose(
            format!("{kept} of {all}"),
            format!("{kept} sur {all}"),
            format!("{kept} de {all}"),
        )
    }

    /// What an import would do.
    pub fn imported_counts(self, added: usize, changed: usize, left: usize) -> String {
        self.choose(
            format!("Added: {added}, replaced: {changed}, left: {left}. A copy is kept first."),
            format!("Ajoutés : {added}, remplacés : {changed}, laissés : {left}. Une copie est gardée d’abord."),
            format!("Se añaden: {added}, se sustituyen: {changed}, se omiten: {left}. Antes se guarda una copia."),
        )
    }

    /// Asks before removing a folder; `into` is where its folders go, if it
    /// holds any.
    pub fn delete_folder(self, folder: &str, into: Option<&str>) -> String {
        let folder = printable(folder);
        let asked = self.choose(
            format!("Delete the folder {folder}?"),
            format!("Supprimer le dossier {folder} ?"),
            format!("¿Eliminar la carpeta {folder}?"),
        );
        let Some(into) = into.map(printable) else {
            return asked;
        };
        let moved = self.choose(
            format!("Its folders move to {into}, with what they hold."),
            format!("Ses dossiers passent dans {into}, avec leur contenu."),
            format!("Sus carpetas pasan a {into}, con su contenido."),
        );
        format!("{asked} {moved}")
    }

    /// An option moving what a removed folder held.
    pub fn move_to(self, folder: &str) -> String {
        let folder = printable(folder);
        self.choose(
            format!("Move to {folder}"),
            format!("Passer dans {folder}"),
            format!("Pasar a {folder}"),
        )
    }

    /// What is chosen for the servers added by hand a folder holds.
    pub fn held_servers(self, count: usize) -> String {
        self.choose(
            format!("Its servers ({count})"),
            format!("Ses serveurs ({count})"),
            format!("Sus servidores ({count})"),
        )
    }

    /// Says what becomes of the servers of the directory a folder holds.
    pub fn discovered_wait(self, count: usize) -> String {
        self.choose(
            format!("Servers of the directory ({count}) return to Unsorted."),
            format!("Les serveurs de l’annuaire ({count}) retournent dans À classer."),
            format!("Los servidores del directorio ({count}) vuelven a Por clasificar."),
        )
    }

    /// What is chosen for the filing rules into a removed folder.
    pub fn held_rules(self, rules: &str) -> String {
        let rules = printable(rules);
        self.choose(
            format!("Filing rules: {rules}"),
            format!("Règles de classement : {rules}"),
            format!("Reglas de clasificación: {rules}"),
        )
    }

    /// Says that the filing rules into a removed folder go with it.
    pub fn rules_removed(self, rules: &str) -> String {
        let rules = printable(rules);
        self.choose(
            format!("Its filing rules are removed too: {rules}"),
            format!("Ses règles de classement sont supprimées aussi : {rules}"),
            format!("Sus reglas de clasificación se eliminan también: {rules}"),
        )
    }

    /// Says how many servers are marked.
    pub fn marked(self, count: usize) -> String {
        self.choose(
            format!("Selected: {count}. Escape clears the selection."),
            format!("Sélection : {count}. Échap l’efface."),
            format!("Seleccionados: {count}. Esc borra la selección."),
        )
    }

    /// Asks before removing a view.
    pub fn delete_view(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Delete the view {name}? No server is removed."),
            format!("Supprimer la vue {name} ? Aucun serveur n’est retiré."),
            format!("¿Eliminar la vista {name}? No se elimina ningún servidor."),
        )
    }

    /// A filing rule, on one line.
    pub fn rule(self, rank: usize, criterion: &Criterion, folder: &str) -> String {
        let (text, folder) = (printable(&criterion.text()), printable(folder));
        let kind = match criterion {
            Criterion::Group(_) => self.choose("group", "groupe", "grupo"),
            Criterion::Groups(_) => self.choose("groups", "groupes", "grupos"),
            Criterion::Name(_) => self.choose("name", "nom", "nombre"),
        };
        format!("{rank}. {kind} {text} → {folder}")
    }

    /// A line naming a rule that gives tags.
    pub fn tag_rule(self, criterion: &Criterion, tags: &[String]) -> String {
        let (text, tags) = (printable(&criterion.text()), printable(&tags.join(", ")));
        let kind = match criterion {
            Criterion::Group(_) => self.choose("group", "groupe", "grupo"),
            Criterion::Groups(_) => self.choose("groups", "groupes", "grupos"),
            Criterion::Name(_) => self.choose("name", "nom", "nombre"),
        };
        format!("{kind} {text} → {tags}")
    }

    /// Says which servers a rule giving tags fits.
    pub fn tagging(self, names: &[&str]) -> String {
        if names.is_empty() {
            return self.matching(names, 0);
        }
        let (count, listed) = (names.len(), self.listed(names));
        self.choose(
            format!("Matching: {count}. {listed}"),
            format!("Correspondent : {count}. {listed}"),
            format!("Coinciden: {count}. {listed}"),
        )
    }

    /// Says how many servers the rules just filed.
    pub fn filed(self, count: usize) -> String {
        self.choose(
            format!("Servers filed: {count}."),
            format!("Serveurs classés : {count}."),
            format!("Servidores clasificados: {count}."),
        )
    }

    /// Says that a password of `sudo` lost every tag and server that offered it.
    pub fn sudo_lost(self, account: &str) -> String {
        let account = printable(account);
        self.choose(
            format!("The sudo password of {account} was offered on tags and servers that no longer exist. It is offered nowhere."),
            format!("Le mot de passe sudo de {account} était proposé sur des tags et des serveurs qui n’existent plus. Il n’est proposé nulle part."),
            format!("La contraseña de sudo de {account} se ofrecía en etiquetas y servidores que ya no existen. No se ofrece en ninguna parte."),
        )
    }

    /// Says where a password of `sudo` is offered.
    pub fn sudo_scope(
        self,
        scope: Option<&crate::inventory::SudoScope>,
        server: &dyn Fn(&crate::inventory::ServerId) -> String,
    ) -> String {
        use crate::inventory::SudoScope;
        match scope {
            None => self.text(Text::SudoDefault).to_owned(),
            Some(SudoScope::Everywhere) => self.text(Text::SudoEverywhere).to_owned(),
            Some(SudoScope::Off) => self.text(Text::SudoNowhere).to_owned(),
            Some(SudoScope::Targets { tags, servers }) => {
                let mut named: Vec<String> = tags.iter().map(|tag| printable(tag)).collect();
                named.extend(
                    servers
                        .iter()
                        .map(|id| format!("@{}", printable(&server(id)))),
                );
                let named = named.join(", ");
                self.choose(
                    format!("Tags and servers: {named}"),
                    format!("Tags et serveurs : {named}"),
                    format!("Etiquetas y servidores: {named}"),
                )
            }
        }
    }

    /// Says that a tag is not used anywhere.
    pub fn tag_unknown(self, tag: &str) -> String {
        let tag = printable(tag);
        self.choose(
            format!("No server, folder or rule uses the tag “{tag}”."),
            format!("Aucun serveur, dossier ni règle n’utilise le tag « {tag} »."),
            format!("Ningún servidor, carpeta ni regla usa la etiqueta «{tag}»."),
        )
    }

    /// Says how many servers the rules chosen, or all of them, would move.
    pub fn reapply(self, count: usize, chosen: usize) -> String {
        match (chosen, self) {
            (0, Self::English) => format!("Servers the rules would move: {count}."),
            (0, Self::French) => format!("Serveurs que les règles déplaceraient : {count}."),
            (0, Self::Spanish) => format!("Servidores que las reglas moverían: {count}."),
            (_, Self::English) => {
                format!("Servers the {chosen} rule(s) chosen would move: {count}.")
            }
            (_, Self::French) => {
                format!("Serveurs que les {chosen} règle(s) choisie(s) déplaceraient : {count}.")
            }
            (_, Self::Spanish) => {
                format!("Servidores que las {chosen} regla(s) elegida(s) moverían: {count}.")
            }
        }
    }

    /// Says that no rule would move a server.
    pub fn nothing_to_move(self) -> String {
        self.choose(
            "No server to move.".to_owned(),
            "Aucun serveur à déplacer.".to_owned(),
            "Ningún servidor que mover.".to_owned(),
        )
    }

    /// Names a server, where it is and where a rule would put it.
    pub fn moving(name: &str, from: &str, to: &str) -> String {
        format!(
            "{} ({} → {})",
            printable(name),
            printable(from),
            printable(to)
        )
    }

    /// Says that a saved rule fits servers filed in other folders.
    pub fn filed_elsewhere(self, count: usize, folder: &str) -> String {
        let folder = printable(folder);
        self.choose(
            format!("The rule is saved. It also fits servers filed elsewhere: {count}. Move them to “{folder}”?"),
            format!("La règle est enregistrée. Elle vise aussi des serveurs rangés ailleurs : {count}. Les déplacer dans « {folder} » ?"),
            format!("La regla está guardada. También corresponde a servidores clasificados en otro sitio: {count}. ¿Moverlos a «{folder}»?"),
        )
    }

    /// Names a manual server and the discovered one it may be.
    pub fn duplicate(self, manual: &str, folder: &str, discovered: &str) -> String {
        let manual = if folder.is_empty() {
            printable(manual)
        } else {
            printable(&format!("{folder}/{manual}"))
        };
        let discovered = printable(discovered);
        self.choose(
            format!("Your server {manual} and the discovered {discovered} name the same machine."),
            format!("Votre serveur {manual} et le serveur découvert {discovered} désignent la même machine."),
            format!("Su servidor {manual} y el descubierto {discovered} designan la misma máquina."),
        )
    }

    /// Says that a merge changes the account used.
    pub fn account_changes(self, before: &str, after: &str) -> String {
        let (before, after) = (printable(before), printable(after));
        self.choose(
            format!("The account used changes: {before} → {after}."),
            format!("Le compte appliqué change : {before} → {after}."),
            format!("La cuenta utilizada cambia: {before} → {after}."),
        )
    }

    /// Says why nothing of a file can be imported.
    pub fn import_error(self, error: &ImportError) -> String {
        let said = |english: &str, french: &str, spanish: &str| {
            self.choose(english, french, spanish).to_owned()
        };
        match error {
            ImportError::Unreadable(reason) => {
                let reason = printable(reason);
                self.choose(
                    format!("The file cannot be read: {reason}"),
                    format!("Fichier illisible : {reason}"),
                    format!("No se puede leer el archivo: {reason}"),
                )
            }
            ImportError::TooLarge => said(
                "The file is too large: 4 MiB at most.",
                "Fichier trop volumineux : 4 Mio au plus.",
                "El archivo es demasiado grande: 4 MiB como máximo.",
            ),
            ImportError::NotText => said(
                "A CSV file is expected in UTF-8.",
                "Un fichier CSV est attendu en UTF-8.",
                "Se espera un archivo CSV en UTF-8.",
            ),
            ImportError::NoNameColumn => said(
                "The first line names no column “name”.",
                "La première ligne ne nomme aucune colonne « name ».",
                "La primera línea no nombra ninguna columna «name».",
            ),
            ImportError::TooMany => said(
                "The file names too many servers: 20000 at most.",
                "Le fichier nomme trop de serveurs : 20000 au plus.",
                "El archivo nombra demasiados servidores: 20000 como máximo.",
            ),
            ImportError::Folder => said(
                "Nothing can be imported into this folder.",
                "Rien ne s’importe dans ce dossier.",
                "No se puede importar nada en esta carpeta.",
            ),
        }
    }

    /// What an import will do, line by line: where, how many, then everything
    /// left aside.
    pub fn import_report(self, plan: &ImportPlan, into: &str) -> Vec<String> {
        /// Most lines about single servers: more would slow the drawing down.
        const SHOWN: usize = 500;
        let into = if into.is_empty() {
            self.text(Text::TopFolder).to_owned()
        } else {
            printable(into)
        };
        let added = plan.added();
        let count = added.len();
        let mut report = vec![self.choose(
            format!("To add into {into}: {count}."),
            format!("À ajouter dans {into} : {count}."),
            format!("A añadir en {into}: {count}."),
        )];
        if !added.is_empty() {
            report.push(self.listed(&added));
        }
        if plan.linked {
            report.push(self.text(Text::ImportLinked).to_owned());
        }
        if !plan.existing.is_empty() {
            let count = plan.existing.len();
            let names: Vec<&str> = plan.existing.iter().map(String::as_str).collect();
            let names = self.listed(&names);
            report.push(self.choose(
                format!("Already there, left as they are: {count}: {names}"),
                format!("Déjà présents, laissés tels quels : {count} : {names}"),
                format!("Ya presentes, sin cambios: {count}: {names}"),
            ));
        }
        if !plan.files.is_empty() {
            let files: Vec<String> = plan
                .files
                .iter()
                .map(|file| file.display().to_string())
                .collect();
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            let files = self.listed(&files);
            report.push(self.choose(
                format!("Files read: {files}"),
                format!("Fichiers lus : {files}"),
                format!("Archivos leídos: {files}"),
            ));
        }
        if !plan.refused.is_empty() {
            let count = plan.refused.len();
            report.push(self.choose(
                format!("Refused: {count}."),
                format!("Refusés : {count}."),
                format!("Rechazados: {count}."),
            ));
        }
        let aside = plan
            .refused
            .iter()
            .map(|refusal| self.refusal(refusal))
            .chain(plan.ignored.iter().map(|ignored| self.ignored(ignored)));
        let more = (plan.refused.len() + plan.ignored.len()).saturating_sub(SHOWN);
        report.extend(aside.take(SHOWN));
        if more > 0 {
            report.push(self.choose(
                format!("And {more} more."),
                format!("Et {more} de plus."),
                format!("Y {more} más."),
            ));
        }
        report
    }

    fn refusal(self, refusal: &Refusal) -> String {
        let name = printable(&refusal.name);
        let reason = match &refusal.reason {
            Reason::MissingName => self
                .choose("no name", "pas de nom", "sin nombre")
                .to_owned(),
            Reason::TooManyFields => self
                .choose(
                    "more values than columns",
                    "plus de valeurs que de colonnes",
                    "más valores que columnas",
                )
                .to_owned(),
            Reason::BadValue(error) => self.organisation_error(error),
            Reason::Twice => self
                .choose(
                    "twice in the same folder",
                    "deux fois dans le même dossier",
                    "dos veces en la misma carpeta",
                )
                .to_owned(),
            Reason::ProxyCommand => self
                .choose(
                    "reached through a ProxyCommand, which SGKterm does not run",
                    "atteint par un ProxyCommand, que SGKterm n’exécute pas",
                    "se alcanza con un ProxyCommand, que SGKterm no ejecuta",
                )
                .to_owned(),
            Reason::ForGit => self
                .choose(
                    "a name made for Git, which opens no shell",
                    "un nom pour Git, qui n’ouvre pas de shell",
                    "un nombre para Git, que no abre ningún shell",
                )
                .to_owned(),
            Reason::UnreadableOption { file, line, option } => {
                let place = printable(&format!("{}:{line}", file.display()));
                let option = printable(option);
                self.choose(
                    format!("{option} cannot be read at {place}"),
                    format!("{option} illisible en {place}"),
                    format!("no se puede leer {option} en {place}"),
                )
            }
        };
        match refusal.line {
            Some(line) => self.choose(
                format!("Line {line}, {name}: {reason}"),
                format!("Ligne {line}, {name} : {reason}"),
                format!("Línea {line}, {name}: {reason}"),
            ),
            None => format!("{name}: {reason}"),
        }
    }

    fn ignored(self, ignored: &Ignored) -> String {
        match ignored {
            Ignored::Column(column) => {
                let column = printable(column);
                self.choose(
                    format!("Column “{column}” left aside."),
                    format!("Colonne « {column} » laissée de côté."),
                    format!("Columna «{column}» omitida."),
                )
            }
            Ignored::SecretColumn(column) => {
                let column = printable(column);
                self.choose(
                    format!("Column “{column}” may hold secrets: nothing of it is kept."),
                    format!("Colonne « {column} » : secrets possibles, rien n’en est gardé."),
                    format!("Columna «{column}»: puede contener secretos, no se guarda nada."),
                )
            }
            Ignored::Option { server, option } => {
                let (server, option) = (printable(server), printable(option));
                self.choose(
                    format!("{server}: {option} is not taken."),
                    format!("{server} : {option} n’est pas repris."),
                    format!("{server}: no se toma {option}."),
                )
            }
            Ignored::Match => self
                .choose(
                    "Match blocks are not read.",
                    "Les blocs Match ne sont pas lus.",
                    "Los bloques Match no se leen.",
                )
                .to_owned(),
            Ignored::MissingJump { server, jump } => {
                let (server, jump) = (printable(server), printable(jump));
                self.choose(
                    format!("{server} crosses {jump}, which is not imported."),
                    format!("{server} passe par {jump}, qui n’est pas importé."),
                    format!("{server} pasa por {jump}, que no se importa."),
                )
            }
        }
    }

    /// Says why the organisation was not changed.
    pub fn organisation_error(self, error: &OrganisationError) -> String {
        let quoted = |text: &str, english: &str, french: &str, spanish: &str| {
            let text = printable(text);
            self.choose(
                format!("{english}: “{text}”"),
                format!("{french} : « {text} »"),
                format!("{spanish}: «{text}»"),
            )
        };
        let said = |english: &str, french: &str, spanish: &str| {
            self.choose(english, french, spanish).to_owned()
        };
        match error {
            OrganisationError::BadName(name) => quoted(
                name,
                "This name cannot be used",
                "Nom inutilisable",
                "Este nombre no se puede usar",
            ),
            OrganisationError::NameTaken(name) => quoted(
                name,
                "This name is already used here",
                "Nom déjà pris à cet endroit",
                "Este nombre ya se usa aquí",
            ),
            OrganisationError::BadAddress(address) => quoted(
                address,
                "Not a host name or IP address",
                "Ni un nom de machine ni une adresse IP",
                "No es un nombre de equipo ni una dirección IP",
            ),
            OrganisationError::BadAccount(account) => quoted(
                account,
                "This account cannot be used",
                "Compte inutilisable",
                "Esta cuenta no se puede usar",
            ),
            OrganisationError::BadPort => said(
                "A port is a number from 1 to 65535.",
                "Un port est un nombre de 1 à 65535.",
                "Un puerto es un número de 1 a 65535.",
            ),
            OrganisationError::BadJump(jump) => quoted(
                jump,
                "This jump host cannot be read",
                "Rebond illisible",
                "No se puede leer este salto",
            ),
            OrganisationError::BadAgent(agent) => quoted(
                agent,
                "An agent is the absolute path of a socket, ~/ then a path, or none",
                "Un agent est le chemin absolu d’un socket, ~/ puis un chemin, ou none",
                "Un agente es la ruta absoluta de un socket, ~/ y una ruta, o none",
            ),
            OrganisationError::BadKeyFile => said(
                "The key file is not a path.",
                "Le fichier de clé n’est pas un chemin.",
                "El archivo de clave no es una ruta.",
            ),
            OrganisationError::BadVariables => said(
                "A variable needs a name of letters, digits and _, and a value without a semicolon.",
                "Une variable demande un nom fait de lettres, chiffres et _, et une valeur sans point-virgule.",
                "Una variable necesita un nombre de letras, cifras y _, y un valor sin punto y coma.",
            ),
            OrganisationError::BadScript => said(
                "A command typed on opening may not hold a control character.",
                "Une commande à l’ouverture ne peut contenir de caractère de contrôle.",
                "Un comando de apertura no puede contener caracteres de control.",
            ),
            OrganisationError::BadProxy(why) => quoted(
                why,
                "This proxy cannot be used",
                "Proxy inutilisable",
                "Proxy inutilizable",
            ),
            OrganisationError::NoMethod => said(
                "At least one way of signing in is needed, each named once.",
                "Il faut au moins une méthode de connexion, chacune une seule fois.",
                "Se necesita al menos un método de acceso, cada uno una sola vez.",
            ),
            OrganisationError::BadTag(tag) => quoted(
                tag,
                "This tag cannot be used",
                "Tag inutilisable",
                "Esta etiqueta no se puede usar",
            ),
            OrganisationError::NoSuchFolder => said(
                "This folder is gone.",
                "Ce dossier n’existe plus.",
                "Esta carpeta ya no existe.",
            ),
            OrganisationError::NoSuchServer => said(
                "This server is gone.",
                "Ce serveur n’existe plus.",
                "Este servidor ya no existe.",
            ),
            OrganisationError::FixedFolder => said(
                "This folder cannot be changed that way.",
                "Ce dossier ne se modifie pas ainsi.",
                "Esta carpeta no se puede cambiar así.",
            ),
            OrganisationError::BadQuery => said(
                "A view needs something to search.",
                "Une vue doit chercher quelque chose.",
                "Una vista necesita algo que buscar.",
            ),
            OrganisationError::NoSuchView => said(
                "This view is gone.",
                "Cette vue n’existe plus.",
                "Esta vista ya no existe.",
            ),
            OrganisationError::BadPattern => said(
                "A rule needs a group or a pattern.",
                "Une règle demande un groupe ou un motif.",
                "Una regla necesita un grupo o un patrón.",
            ),
            OrganisationError::NoSuchIdentity => said(
                "This identity is gone.",
                "Cette identité n’existe plus.",
                "Esta identidad ya no existe.",
            ),
            OrganisationError::NoSuchRule => said(
                "This rule is gone.",
                "Cette règle n’existe plus.",
                "Esta regla ya no existe.",
            ),
            OrganisationError::NoTag => said(
                "A rule needs at least one tag.",
                "Une règle demande au moins un tag.",
                "Una regla necesita al menos una etiqueta.",
            ),
            OrganisationError::NoAccount => said(
                "Type an account name.",
                "Saisissez un nom de compte.",
                "Escriba un nombre de cuenta.",
            ),
            OrganisationError::FolderCycle => said(
                "A folder cannot go inside itself.",
                "Un dossier ne peut pas se contenir lui-même.",
                "Una carpeta no puede estar dentro de sí misma.",
            ),
        }
    }

    /// Names the realm last read.
    pub fn read_from(self, realm: &str) -> String {
        let realm = printable(realm);
        self.choose(
            format!("Last reading: {realm}."),
            format!("Dernière lecture : {realm}."),
            format!("Última lectura: {realm}."),
        )
    }

    /// Says which discovered servers a rule matches.
    pub fn matching(self, names: &[&str], waiting: usize) -> String {
        if names.is_empty() {
            return self
                .choose(
                    "No server matches yet.",
                    "Aucun serveur ne correspond pour l’instant.",
                    "Todavía no coincide ningún servidor.",
                )
                .to_owned();
        }
        let count = names.len();
        let listed = self.listed(names);
        self.choose(
            format!("Matching: {count}, of which waiting to be filed: {waiting}. {listed}"),
            format!("Correspondent : {count}, dont à classer : {waiting}. {listed}"),
            format!("Coinciden: {count}, sin clasificar: {waiting}. {listed}"),
        )
    }

    /// Says that a folder already gives a tag.
    pub fn tag_given(self, tag: &str) -> String {
        let tag = printable(tag);
        self.choose(
            format!("A folder already gives the tag “{tag}”."),
            format!("Un dossier donne déjà le tag « {tag} »."),
            format!("Una carpeta ya da la etiqueta «{tag}»."),
        )
    }

    /// Says how many servers a list leaves out.
    pub fn more_servers(self, count: usize) -> String {
        self.choose(
            format!("{count} more: narrow the search."),
            format!("{count} de plus : précisez la recherche."),
            format!("{count} más: afine la búsqueda."),
        )
    }

    /// Names the servers whose removal waits.
    pub fn awaiting_removal(self, names: &[String]) -> String {
        // A long list would push the buttons out of sight.
        const SHOWN: usize = 8;
        let more = names.len().saturating_sub(SHOWN);
        let mut listed = printable(&names[..names.len() - more].join(", "));
        if more > 0 {
            listed = format!("{listed} (+{more})");
        }
        self.choose(
            format!("No longer found, and to be removed: {listed}."),
            format!("Introuvables, et à retirer : {listed}."),
            format!("Ya no aparecen y habría que retirarlos: {listed}."),
        )
    }

    /// Says why the directory could not be read.
    pub fn directory_error(self, error: &DirectoryError) -> String {
        match error {
            DirectoryError::NotFound { realm } => {
                let realm = printable(realm);
                self.choose(
                    format!("No directory is known for {realm}."),
                    format!("Aucun annuaire connu pour {realm}."),
                    format!("No se conoce ningún directorio para {realm}."),
                )
            }
            DirectoryError::Unreachable { server, reason } => {
                let (server, reason) = (printable(server), printable(reason));
                self.choose(
                    format!("Cannot reach the directory {server}: {reason}"),
                    format!("Annuaire {server} injoignable : {reason}"),
                    format!("No se puede acceder al directorio {server}: {reason}"),
                )
            }
            DirectoryError::Refused { server, reason } => {
                let (server, reason) = (printable(server), printable(reason));
                self.choose(
                    format!("The directory {server} refused the ticket: {reason}"),
                    format!("L’annuaire {server} a refusé le ticket : {reason}"),
                    format!("El directorio {server} rechazó el ticket: {reason}"),
                )
            }
            DirectoryError::Unsupported { server } => {
                let server = printable(server);
                self.choose(
                    format!("The directory {server} is neither FreeIPA nor Active Directory: signing in with your ticket works, servers are not discovered. If it is one of them, say so in the directory settings."),
                    format!("L’annuaire {server} n’est ni FreeIPA ni Active Directory : la connexion avec votre ticket fonctionne, les serveurs ne sont pas découverts. S’il en est un, dites-le dans les réglages de l’annuaire."),
                    format!("El directorio {server} no es FreeIPA ni Active Directory: la conexión con su ticket funciona, los servidores no se descubren. Si es uno de ellos, indíquelo en los ajustes del directorio."),
                )
            }
            DirectoryError::Failed { server, reason } => {
                let (server, reason) = (printable(server), printable(reason));
                self.choose(
                    format!("Reading the directory {server} failed: {reason}"),
                    format!("La lecture de l’annuaire {server} a échoué : {reason}"),
                    format!("Falló la lectura del directorio {server}: {reason}"),
                )
            }
        }
    }

    /// Says what a discovery took away or would take, if it did.
    pub fn inventory_changes(self, changes: &Changes) -> Option<String> {
        let mut said = Vec::new();
        if !changes.removed.is_empty() {
            let names = printable(&changes.removed.join(", "));
            said.push(self.choose(
                format!("Removed from the inventory: {names}."),
                format!("Retirés de l’inventaire : {names}."),
                format!("Retirados del inventario: {names}."),
            ));
        }
        if !changes.awaiting.is_empty() {
            let count = changes.awaiting.len();
            said.push(self.choose(
                format!("The discovery would remove {count} servers: confirm in the server list."),
                format!(
                    "La découverte retirerait {count} serveurs : confirmez dans la liste des \
                     serveurs."
                ),
                format!(
                    "El descubrimiento retiraría {count} servidores: confírmelo en la lista de \
                     servidores."
                ),
            ));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// Says why Kerberos did not open an account, as the end of a sentence.
    pub fn kerberos_failure(self, failure: &KerberosFailure) -> String {
        let said = match failure {
            KerberosFailure::NoTicket => self.choose(
                "no ticket on this computer",
                "aucun ticket sur cet ordinateur",
                "no hay ningún ticket en este equipo",
            ),
            KerberosFailure::Expired => self.choose(
                "the ticket has expired",
                "le ticket a expiré",
                "el ticket ha caducado",
            ),
            KerberosFailure::UnknownService { service } => {
                let service = printable(service);
                return self.choose(
                    format!("the realm does not know {service}"),
                    format!("le royaume ne connaît pas {service}"),
                    format!("el dominio no conoce {service}"),
                );
            }
            KerberosFailure::NoKdc => self.choose(
                "no Kerberos server of the realm answered",
                "aucun serveur Kerberos du royaume n’a répondu",
                "ningún servidor Kerberos del dominio respondió",
            ),
            KerberosFailure::Refused => self.choose(
                "the server refused the ticket for this account",
                "le serveur a refusé le ticket pour ce compte",
                "el servidor rechazó el ticket para esta cuenta",
            ),
            KerberosFailure::Other { reason } => return printable(reason),
        };
        said.to_owned()
    }

    /// Says why a session is over.
    pub fn session_ended(self, end: &SessionEnd) -> String {
        match end {
            SessionEnd::Exited(status) => self.process_ended(*status),
            SessionEnd::Failed(error) => self.ssh_error(error),
        }
    }

    fn method(self, method: Method) -> &'static str {
        match method {
            Method::Kerberos => "Kerberos",
            Method::PublicKey => self.choose("key", "clé", "clave"),
            Method::KeyboardInteractive => self.choose(
                "keyboard-interactive",
                "questions du serveur",
                "preguntas del servidor",
            ),
            Method::Password => self.choose("password", "mot de passe", "contraseña"),
        }
    }

    /// Yes or no, as a setting says it.
    pub fn yes_or_no(self, yes: bool) -> &'static str {
        if yes {
            self.choose("yes", "oui", "sí")
        } else {
            self.choose("no", "non", "no")
        }
    }

    /// Said in the banner when only some participants wait for a password.
    pub fn sync_mixed_prompts(self, waiting: usize, panes: usize) -> String {
        self.choose(
            format!(
                "Careful: sudo or su asks for a password in {waiting} of {panes} panes. What you type goes to all of them."
            ),
            format!(
                "Attention : {waiting} panneau(x) sur {panes} demandent un mot de passe sudo ou su. Ce que vous tapez va à tous."
            ),
            format!(
                "Atención: {waiting} de {panes} paneles piden una contraseña de sudo o su. Lo que escriba va a todos."
            ),
        )
    }

    /// The banner of synchronized input.
    pub fn sync_banner(self, panes: usize) -> String {
        let one = panes == 1;
        self.choose(
            format!(
                "Synchronized input: what you type, passwords included, goes to {panes} pane{}.",
                if one { "" } else { "s" }
            ),
            format!(
                "Saisie synchronisée : ce que vous tapez, mots de passe compris, va à {panes} panneau{}.",
                if one { "" } else { "x" }
            ),
            format!(
                "Entrada sincronizada: lo que escribe, contraseñas incluidas, va a {panes} panel{}.",
                if one { "" } else { "es" }
            ),
        )
    }

    /// How much a paste would send, and where.
    pub fn sync_paste(self, lines: usize, panes: usize) -> String {
        self.choose(
            format!("Lines: {lines}. Panes receiving them: {panes}."),
            format!("Lignes : {lines}. Panneaux qui les recevront : {panes}."),
            format!("Líneas: {lines}. Paneles que las recibirán: {panes}."),
        )
    }

    /// What a paste of several lines would do.
    pub fn paste_lines(self, lines: usize) -> String {
        self.choose(
            format!("Lines: {lines}. The program may run each one as it arrives."),
            format!("Lignes : {lines}. Le programme peut exécuter chacune dès son arrivée."),
            format!("Líneas: {lines}. El programa puede ejecutar cada una al llegar."),
        )
    }

    /// The sensitive servers among those receiving a paste.
    pub fn sensitive_among(self, names: &str) -> String {
        self.choose(
            format!("Sensitive servers among them: {names}."),
            format!("Serveurs sensibles parmi eux : {names}."),
            format!("Servidores sensibles entre ellos: {names}."),
        )
    }

    /// What a workspace opens.
    pub fn opens_panes(self, names: &[String]) -> String {
        let count = names.len();
        let one = count == 1;
        let names = names.join(", ");
        self.choose(
            format!("{count} pane{}: {names}", if one { "" } else { "s" }),
            format!("{count} panneau{} : {names}", if one { "" } else { "x" }),
            format!("{count} panel{}: {names}", if one { "" } else { "es" }),
        )
    }

    /// Says which tunnel a question comes from.
    pub fn tunnel_asking(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Tunnel: {name}"),
            format!("Tunnel : {name}"),
            format!("Túnel: {name}"),
        )
    }

    /// What listening on an address beyond the loopback opens.
    pub fn exposes(self, address: &str) -> String {
        self.choose(
            format!("This tunnel listens on {address}: other computers able to reach it can use it, without any authentication."),
            format!("Ce tunnel écoute sur {address} : d’autres machines qui l’atteignent pourront l’utiliser, sans aucune authentification."),
            format!("Este túnel escucha en {address}: otros equipos que lo alcancen podrán usarlo, sin autenticación alguna."),
        )
    }

    /// Why a tunnel was not kept.
    pub fn tunnel_error(self, error: TunnelError) -> &'static str {
        match error {
            TunnelError::BadName => self.choose(
                "A tunnel needs a name.",
                "Un tunnel a besoin d’un nom.",
                "Un túnel necesita un nombre.",
            ),
            TunnelError::NameTaken => self.choose(
                "This name is already taken.",
                "Ce nom est déjà pris.",
                "Este nombre ya está en uso.",
            ),
            TunnelError::BadServer => self.choose(
                "Name the server the tunnel goes through.",
                "Nommez le serveur par lequel passe le tunnel.",
                "Indique el servidor por el que pasa el túnel.",
            ),
            TunnelError::BadDestination => self.choose(
                "The destination is written host:port.",
                "La destination s’écrit hôte:port.",
                "El destino se escribe equipo:puerto.",
            ),
            TunnelError::BadAddress => self.choose(
                "This listening address cannot be used; a proxy only listens on this computer.",
                "Cette adresse d’écoute ne peut pas être utilisée ; un proxy n’écoute qu’en local.",
                "Esta dirección de escucha no se puede usar; un proxy solo escucha en local.",
            ),
            TunnelError::BadPort => self.choose(
                "A port is between 0 and 65535.",
                "Un port va de 0 à 65535.",
                "Un puerto va de 0 a 65535.",
            ),
            TunnelError::Gone => self.choose(
                "It is no longer there.",
                "Il n’existe plus.",
                "Ya no existe.",
            ),
        }
    }

    /// Says how many lines of the palette are not shown.
    pub fn palette_left_out(self, count: usize) -> String {
        self.choose(
            format!("{count} more: type to narrow the list."),
            format!("{count} de plus : précisez la recherche."),
            format!("{count} más: precise la búsqueda."),
        )
    }

    /// Where a tunnel leads, without how it is doing.
    pub fn tunnel_route(self, tunnel: &Tunnel) -> String {
        let server = match &tunnel.origin {
            Origin::Remote { typed, .. } => typed.server.as_str(),
            Origin::Local => "",
        };
        self.forward_route(&tunnel.forward, server)
    }

    /// Where a forwarding leads, through a server.
    fn forward_route(self, forward: &Forward, server: &str) -> String {
        let listened = |bind: &Option<String>, port: u16| match bind {
            Some(bind) => format!("{bind}:{port}"),
            None => port.to_string(),
        };
        match forward {
            Forward::Local {
                bind,
                port,
                host,
                host_port,
            } => {
                let from = listened(bind, *port);
                self.choose(
                    format!("This computer:{from} → {host}:{host_port}, through {server}"),
                    format!("Ce poste:{from} → {host}:{host_port}, par {server}"),
                    format!("Este equipo:{from} → {host}:{host_port}, por {server}"),
                )
            }
            Forward::Remote {
                bind,
                port,
                host,
                host_port,
            } => {
                let from = listened(bind, *port);
                self.choose(
                    format!("{server}:{from} → here {host}:{host_port}"),
                    format!("{server}:{from} → ici {host}:{host_port}"),
                    format!("{server}:{from} → aquí {host}:{host_port}"),
                )
            }
            Forward::Dynamic { port } => self.choose(
                format!("SOCKS proxy on port {port}, through {server}"),
                format!("Proxy SOCKS sur le port {port}, par {server}"),
                format!("Proxy SOCKS en el puerto {port}, por {server}"),
            ),
        }
    }

    /// Where a tunnel leads, through which server, and how it is doing.
    pub fn tunnel_detail(
        self,
        forward: &Forward,
        server: &str,
        activity: Option<&Activity>,
    ) -> String {
        let leads = self.forward_route(forward, server);
        let stopped = || self.choose("stopped", "arrêté", "detenido").to_owned();
        let mut state = match activity.map(|activity| &activity.state) {
            None | Some(State::Stopped) => stopped(),
            Some(State::Connecting) => self
                .choose("connecting", "connexion en cours", "conectando")
                .to_owned(),
            Some(State::Listening(port)) => self.choose(
                format!("open on port {port}"),
                format!("ouvert sur le port {port}"),
                format!("abierto en el puerto {port}"),
            ),
            Some(State::Failed(error)) => self.ssh_error(error),
        };
        let unreachable = activity
            .filter(|activity| activity.is_active())
            .and_then(|activity| activity.unreachable.as_deref());
        if let Some(destination) = unreachable {
            state += &self.choose(
                format!("; could not reach {destination}"),
                format!(" ; {destination} injoignable"),
                format!("; no se pudo conectar con {destination}"),
            );
        }
        format!("{leads} — {state}")
    }

    /// Why a snippet was not kept.
    pub fn snippet_error(self, error: SnippetError) -> &'static str {
        match error {
            SnippetError::BadName => self.choose(
                "A snippet needs a name, without /.",
                "Un snippet a besoin d’un nom, sans /.",
                "Un fragmento necesita un nombre, sin /.",
            ),
            SnippetError::NameTaken => self.choose(
                "This folder already holds a snippet of this name.",
                "Ce dossier contient déjà un snippet de ce nom.",
                "Esta carpeta ya tiene un fragmento con ese nombre.",
            ),
            SnippetError::BadFolder => self.choose(
                "Folders are written a/b, each with a name.",
                "Les dossiers s’écrivent a/b, chacun avec un nom.",
                "Las carpetas se escriben a/b, cada una con nombre.",
            ),
            SnippetError::BadTag => self.choose(
                "This tag cannot be used.",
                "Ce tag ne peut pas être utilisé.",
                "Esta etiqueta no se puede usar.",
            ),
            SnippetError::NoText => self.choose(
                "There is nothing to send.",
                "Il n’y a rien à envoyer.",
                "No hay nada que enviar.",
            ),
            SnippetError::BadText => self.choose(
                "The text holds characters that cannot be sent, or is too long.",
                "Le texte contient des caractères qui ne s’envoient pas, ou est trop long.",
                "El texto contiene caracteres que no se envían, o es demasiado largo.",
            ),
            SnippetError::Gone => self.choose(
                "It is no longer there.",
                "Il n’existe plus.",
                "Ya no existe.",
            ),
        }
    }

    /// Why a workspace was not named.
    pub fn name_error(self, error: NameError) -> &'static str {
        match error {
            NameError::Bad => self.choose(
                "This name cannot be used.",
                "Ce nom ne peut pas être utilisé.",
                "Este nombre no se puede usar.",
            ),
            NameError::Taken => self.choose(
                "This name is already taken.",
                "Ce nom est déjà pris.",
                "Este nombre ya está en uso.",
            ),
            NameError::Gone => self.choose(
                "It is no longer there.",
                "Il n’existe plus.",
                "Ya no existe.",
            ),
        }
    }

    /// A file of SGKterm that cannot be read, and is left as it is.
    pub fn file_left_alone(self, file: &str, error: &LoadError) -> String {
        let reason = match error {
            LoadError::Unreadable(reason) | LoadError::Damaged(reason) => printable(reason),
            LoadError::Newer => self
                .choose(
                    "it comes from a newer version",
                    "il vient d’une version plus récente",
                    "procede de una versión más reciente",
                )
                .to_owned(),
        };
        self.choose(
            format!("{file} cannot be read and is left as it is: {reason}."),
            format!("{file} est illisible et laissé tel quel : {reason}."),
            format!("No se puede leer {file} y se deja como está: {reason}."),
        )
    }

    /// What leaving `count` sessions that resume in `tmux` leaves on the servers.
    pub fn tmux_left(self, count: usize) -> String {
        self.choose(
            format!(
                "{count} tmux session(s) are kept on the servers. End them, or keep them to resume later? A session still used from another place is never ended."
            ),
            format!(
                "{count} session(s) tmux sont gardées sur les serveurs. Les terminer, ou les garder pour les reprendre plus tard ? Une session encore utilisée ailleurs n’est jamais terminée."
            ),
            format!(
                "{count} sesión(es) tmux se conservan en los servidores. ¿Terminarlas o mantenerlas para retomarlas después? Una sesión que se usa en otro lugar nunca se termina."
            ),
        )
    }

    /// How many sessions closing a tab would end.
    pub fn running_sessions(self, count: usize) -> String {
        self.choose(
            format!("{count} sessions are still running in it."),
            format!("{count} sessions y sont encore en cours."),
            format!("Todavía hay {count} sesiones en curso."),
        )
    }

    /// The grid asked for does not fit the window.
    pub fn too_small_for(self, count: usize) -> String {
        self.choose(
            format!("The window is too small for {count} panes: enlarge it, or select fewer servers."),
            format!("La fenêtre est trop petite pour {count} panneaux : agrandissez-la, ou choisissez moins de serveurs."),
            format!("La ventana es demasiado pequeña para {count} paneles: amplíela o elija menos servidores."),
        )
    }

    /// Asks for the new shortcut of a command.
    pub fn press_a_shortcut(self, command: &str) -> String {
        self.choose(
            format!("Type the new shortcut of “{command}”. Escape gives up, Backspace removes it."),
            format!("Tapez le nouveau raccourci de « {command} ». Échap annule, ⌫ le retire."),
            format!("Teclee el nuevo atajo de «{command}». Esc cancela, Retroceso lo quita."),
        )
    }

    /// Says why a chord cannot be a shortcut.
    pub fn shortcut_refused(self, chord: &str, refusal: ShortcutRefusal, system: System) -> String {
        let chord = printable(chord);
        match (refusal, system) {
            (ShortcutRefusal::Modifier, System::Mac) => self.choose(
                format!("{chord} cannot be used: a shortcut holds ⌘, is Control and Tab, or is a function key."),
                format!("{chord} ne peut pas servir : un raccourci comprend ⌘, ou est Contrôle et Tabulation, ou une touche de fonction."),
                format!("{chord} no sirve: un atajo incluye ⌘, o es Control y Tabulador, o una tecla de función."),
            ),
            (ShortcutRefusal::Modifier, System::Linux) => self.choose(
                format!("{chord} cannot be used: a shortcut holds Super, or Control with Shift or Alt, or is a function key."),
                format!("{chord} ne peut pas servir : un raccourci comprend Super, ou Contrôle avec Maj ou Alt, ou est une touche de fonction."),
                format!("{chord} no sirve: un atajo incluye Super, o Control con Mayús o Alt, o es una tecla de función."),
            ),
            (ShortcutRefusal::Reserved, _) => self.choose(
                format!("{chord} is kept for the tabs and the lists."),
                format!("{chord} est réservé aux onglets et aux listes."),
                format!("{chord} está reservado a las pestañas y las listas."),
            ),
        }
    }

    /// Asks before taking a shortcut from the command that has it.
    pub fn shortcut_taken(self, chord: &str, holder: &str) -> String {
        let chord = printable(chord);
        self.choose(
            format!(
                "{chord} is the shortcut of “{holder}”. Return takes it from it, Escape gives up."
            ),
            format!("{chord} sert déjà à « {holder} ». Entrée le lui retire, Échap annule."),
            format!("{chord} es el atajo de «{holder}». Intro se lo quita, Esc cancela."),
        )
    }

    /// The choice of another session of the server of the divided pane.
    pub fn same_server(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Same server: {name}"),
            format!("Même serveur : {name}"),
            format!("Mismo servidor: {name}"),
        )
    }

    /// The choice of moving the panes of another tab into a pane.
    pub fn move_tab(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("Move the tab “{name}” here"),
            format!("Déplacer ici l’onglet « {name} »"),
            format!("Traer aquí la pestaña «{name}»"),
        )
    }

    /// The server a pane was opened on has left the inventory.
    pub fn server_gone(self, name: &str) -> String {
        let name = printable(name);
        self.choose(
            format!("{name} is no longer in the inventory."),
            format!("{name} n’est plus dans l’inventaire."),
            format!("{name} ya no está en el inventario."),
        )
    }

    /// Says why a connection failed.
    pub fn ssh_error(self, error: &SshError) -> String {
        match error {
            SshError::CannotListen { address, reason } => {
                let (address, reason) = (printable(address), printable(reason));
                self.choose(
                    format!("Cannot listen on {address}: {reason}"),
                    format!("Impossible d’écouter sur {address} : {reason}"),
                    format!("No se puede escuchar en {address}: {reason}"),
                )
            }
            SshError::ForwardRefused { server } => self.choose(
                format!("{server} refused to listen for the tunnel."),
                format!("{server} a refusé d’écouter pour le tunnel."),
                format!("{server} se negó a escuchar para el túnel."),
            ),
            SshError::NoServer => self.route_error(&RouteError::NoServer),
            SshError::Unreachable { server, reason } => {
                let reason = printable(reason);
                self.choose(
                    format!("Cannot reach {server}: {reason}"),
                    format!("{server} est injoignable : {reason}"),
                    format!("No se puede acceder a {server}: {reason}"),
                )
            }
            SshError::TimedOut { server } => self.choose(
                format!("{server} did not answer in time."),
                format!("{server} n’a pas répondu à temps."),
                format!("{server} no respondió a tiempo."),
            ),
            SshError::HostKeyRefused { server } => self.choose(
                format!("The key of {server} was not trusted: connection abandoned."),
                format!("La clé de {server} n’a pas été acceptée : connexion abandonnée."),
                format!("No se aceptó la clave de {server}: conexión abandonada."),
            ),
            SshError::HostKeyChanged {
                server,
                file,
                line,
                fingerprint,
            } => {
                let place = format!("{}:{line}", file.display());
                self.choose(
                    format!(
                        "WARNING: the key of {server} has changed. Someone may be intercepting \
                         the connection. Presented: {fingerprint}. Recorded in {place}. \
                         Remove that line only once the change is confirmed."
                    ),
                    format!(
                        "ATTENTION : la clé de {server} a changé. La connexion est peut-être \
                         interceptée. Présentée : {fingerprint}. Enregistrée dans {place}. \
                         Ne retirez cette ligne qu’une fois le changement confirmé."
                    ),
                    format!(
                        "ATENCIÓN: la clave de {server} ha cambiado. Puede que alguien esté \
                         interceptando la conexión. Presentada: {fingerprint}. Registrada en \
                         {place}. Elimine esa línea solo cuando el cambio esté confirmado."
                    ),
                )
            }
            SshError::HostKeyNotInDirectory {
                server,
                fingerprint,
            } => self.choose(
                format!(
                    "WARNING: {server} presents a key the directory does not record for it. \
                     Someone may be intercepting the connection. Presented: {fingerprint}."
                ),
                format!(
                    "ATTENTION : {server} présente une clé que l’annuaire ne lui connaît pas. \
                     La connexion est peut-être interceptée. Présentée : {fingerprint}."
                ),
                format!(
                    "ATENCIÓN: {server} presenta una clave que el directorio no tiene \
                     registrada. Puede que alguien esté interceptando la conexión. \
                     Presentada: {fingerprint}."
                ),
            ),
            SshError::HostKeyRevoked { server, file, line } => {
                let place = format!("{}:{line}", file.display());
                self.choose(
                    format!("The key of {server} is revoked by {place}."),
                    format!("La clé de {server} est révoquée par {place}."),
                    format!("La clave de {server} está revocada por {place}."),
                )
            }
            SshError::KnownHosts { reason } => {
                let reason = printable(reason);
                self.choose(
                    format!("Cannot use the known hosts file: {reason}"),
                    format!("Fichier des serveurs connus inutilisable : {reason}"),
                    format!("No se puede usar el archivo de servidores conocidos: {reason}"),
                )
            }
            SshError::AuthenticationFailed {
                server,
                tried,
                kerberos,
            } => {
                let tried: Vec<_> = tried.iter().map(|method| self.method(*method)).collect();
                let tried = if tried.is_empty() {
                    self.choose(
                        "no method possible",
                        "aucune méthode possible",
                        "ningún método posible",
                    )
                    .to_owned()
                } else {
                    tried.join(", ")
                };
                let refused = self.choose(
                    format!("Authentication refused by {server} ({tried})."),
                    format!("Authentification refusée par {server} ({tried})."),
                    format!("Autenticación rechazada por {server} ({tried})."),
                );
                match kerberos {
                    None => refused,
                    Some(failure) => {
                        let reason = self.kerberos_failure(failure);
                        format!("{refused} Kerberos: {reason}.")
                    }
                }
            }
            SshError::Cancelled => self
                .choose(
                    "Connection cancelled.",
                    "Connexion annulée.",
                    "Conexión cancelada.",
                )
                .to_owned(),
            SshError::ConnectionLost { server } => self.choose(
                format!("The connection to {server} was lost."),
                format!("La connexion à {server} est perdue."),
                format!("Se perdió la conexión con {server}."),
            ),
            SshError::Protocol { server, reason } => {
                let reason = printable(reason);
                self.choose(
                    format!("SSH error with {server}: {reason}"),
                    format!("Erreur SSH avec {server} : {reason}"),
                    format!("Error de SSH con {server}: {reason}"),
                )
            }
        }
    }
}

/// A length of time as hours and minutes, which read the same in every language.
fn duration(length: Duration) -> String {
    let minutes = length.as_secs() / 60;
    match minutes / 60 {
        0 => format!("{minutes} min"),
        hours if hours < 48 => format!("{hours} h {} min", minutes % 60),
        hours => format!("{} d", hours / 24),
    }
}
