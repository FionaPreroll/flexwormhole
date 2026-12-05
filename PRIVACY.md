# Datenschutz / Privacy

*Deutsch weiter unten. The app shows the German text under Einstellungen > Datenschutz
(crates/app/privacy-de.txt); keep both in step.*

## English

Flexwormhole collects no data. It has no account, no ads, no analytics and no server of its
own. This page explains who sees what during a transfer.

**Transferred files and text** are end-to-end encrypted. The key is derived from the wormhole
code, which only the sender and the receiver know. No server can read the content.

**Rendezvous (mailbox) server.** To find each other, both devices connect to a rendezvous
server. The default is `relay.magic-wormhole.io`, run by the magic-wormhole project. It sees
IP addresses, the time, the number at the start of the code and encrypted messages. It sees
neither file names nor content.

**Relay (transit) server.** If the devices cannot connect directly, the encrypted data goes
through a relay server (default `transit.magic-wormhole.io`). It sees IP addresses and the
amount of data, not the content.

**Own servers** can be set in the settings; their operator's rules apply then.

**Permissions.** Camera: only to read QR codes; images are processed on the device and neither
stored nor sent. All files access: only to pick files to send and to save received files in
the chosen folder. Notifications: transfer progress. Internet and Wi-Fi state: the transfer
itself.

**Stored data.** Settings (receive folder, servers) stay on the device. Received files are in
the chosen folder. Shared files are copied to the app's private cache for the transfer.

**Contact:** <https://github.com/FionaPreroll/flexwormhole/issues>

## Deutsch

Flexwormhole sammelt keine Daten. Es gibt kein Konto, keine Werbung, keine Analyse und keinen
eigenen Server. Diese Seite erklärt, wer bei einer Übertragung was sieht.

**Übertragene Dateien und Texte** werden Ende-zu-Ende-verschlüsselt. Der Schlüssel entsteht aus
dem Wormhole-Code, den nur Sender und Empfänger kennen. Kein Server kann den Inhalt lesen.

**Vermittlungsserver.** Damit sich zwei Geräte finden, verbinden sich beide mit einem
Vermittlungsserver (Rendezvous). Standard ist `relay.magic-wormhole.io`, betrieben vom
magic-wormhole-Projekt. Der Server sieht die IP-Adressen, den Zeitpunkt, die Zahl am Anfang des
Codes und verschlüsselte Nachrichten. Er sieht weder Dateinamen noch Inhalte.

**Relay-Server.** Klappt keine direkte Verbindung, laufen die verschlüsselten Daten über einen
Relay-Server (Standard: `transit.magic-wormhole.io`). Er sieht die IP-Adressen und die
Datenmenge, nicht den Inhalt.

**Eigene Server** lassen sich in den Einstellungen eintragen; dann gelten die Regeln ihres
Betreibers.

**Berechtigungen.** Kamera: nur zum Lesen von QR-Codes; die Bilder werden auf dem Gerät
ausgewertet und weder gespeichert noch gesendet. Zugriff auf alle Dateien: nur, um Dateien zum
Senden auszuwählen und Empfangenes im gewählten Ordner zu speichern. Benachrichtigungen:
Fortschritt einer Übertragung. Internet und WLAN-Status: für die Übertragung selbst.

**Gespeicherte Daten.** Die Einstellungen (Empfangsordner, Server) liegen nur auf dem Gerät.
Empfangene Dateien liegen im gewählten Ordner. Geteilte Dateien werden für die Übertragung kurz
in den privaten Zwischenspeicher der App kopiert.

**Kontakt:** <https://github.com/FionaPreroll/flexwormhole/issues>
