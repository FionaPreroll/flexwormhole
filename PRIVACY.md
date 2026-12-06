# Privacy

*The app shows this notice under Settings > Privacy, in English
(`crates/app/text/en/privacy.txt`) or German (`crates/app/text/de/privacy.txt`).
Keep all three in step.*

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

**Update check.** Only in the version from GitHub, and only when it is turned on in the
settings: the app asks GitHub for a new version at most once a day. GitHub sees the IP address
of the device. The F-Droid and Google Play versions have no update check.

**Stored data.** Settings (receive folder, servers, language) stay on the device. Received
files are in the chosen folder. Shared files are copied to the app's private cache for the
transfer.

**Contact:** <https://github.com/FionaPreroll/flexwormhole/issues>
