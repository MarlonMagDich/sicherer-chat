# Store entries (BA-14 Android; BA-15 adds iOS)

Listing texts live in `code/app/fastlane/metadata/android/de-DE/` (uploaded by fastlane `supply`);
screenshots come from the emulator in CI (`tests/app_rauchtest.mjs`). Privacy policy URL:
`https://chat.marlonmagdich.de/datenschutz.html` (`/datenschutz` redirects).

## Play Console – app setup
- App name „Sicherer Chat“, package `de.marlonmagdich.chat`, default language de-DE, app (not game), free.
- Category: Kommunikation. Contact e-mail: the admin's developer e-mail. Website: https://chat.marlonmagdich.de
- Play App Signing on; upload key = access entry `android-upload-schluessel` (cert SHA-256 in field `sha256`).
- Ads: none. Target audience: 18+ (not designed for children). News app: no. Government app: no.
- App access: registration needs an invite → reviewers get one: create with `server einladung` on the LXC
  (see `code/README.md` „Operations“) and enter it under „App-Zugriff“ with the steps
  „Konto erstellen → Einladungscode eingeben → Benutzername + Passphrase“.

## Data safety (Datensicherheit)
| Question | Answer | Reason |
|---|---|---|
| Collects or shares user data? | Yes, collects; no sharing | account name, device keys, push token reach the server |
| Encrypted in transit? | Yes | TLS; content additionally E2E (MLS) |
| Users can request deletion? | Yes | in-app „Konto löschen“ deletes all server data |
| Personal info → Name / user IDs | User IDs: collected, required, purpose „App-Funktionalität“, „Kontoverwaltung“ | username (pseudonym) |
| Messages, photos, files | Not collected | end-to-end encrypted, the operator cannot read them; Play's definition excludes data that only the user and recipients can access |
| Device or other IDs | Collected, optional, App-Funktionalität | FCM token, only with notifications on |
| App activity, location, contacts, financial, health, audio, web history, diagnostics | Not collected | no analytics, no crash reporting |
| Reports (Melden) | Messages → Other in-app messages: collected, optional, purpose „Betrugsprävention, Sicherheit und Compliance“ | user-chosen messages sealed to the operator |
| Data shared with third parties | No | Cloudflare and Google act as service providers (processing on our behalf, not „sharing“ per Play definition) |

## Content rating (IARC questionnaire)
- Category: „Kommunikation / soziale Netzwerke“ – app lets users communicate.
- Violence, sexuality, language, controlled substances, gambling: none in the app's own content → No.
- User interaction: users can interact / exchange content: **Yes**; shares location: No; digital purchases: No.
- User-generated content moderation: report („Melden“) and block („Kontakt blockieren“) in the app: Yes.
- Expected result: USK „ab 12“ / PEGI 12 class with „Nutzerinteraktion“ notice (typical for messengers).

## Release
- CI (`.github/workflows/android.yml`) uploads every main build whose web part matches the signed release to
  the internal track (`draft` until the app was published once; dispatch with `status: completed` after that).
- Promotion internal → production by the admin in Play Console after acceptance (or `supply --track_promote_to`).
- Personal developer accounts created after 2023-11-13 need a closed test with ≥ 12 testers for 14 days before
  production access.
