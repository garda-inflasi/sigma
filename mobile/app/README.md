# Garda Lapangan

Field officer app: Flutter UI on top of the SDK in `../sdk`. Structure and naming rules: `docs/prd-garda-lapangan-flutter.md` §14.2.

- `make app/check`: every check of the app and the SDK
- `make app/bridge`: regenerate the Dart bridge after changing `garda-sdk-ffi`
- `make app/build/android`, `make app/build/ios`: release build

Settings are chosen at build time from `config/<flavor>.json`. Firebase and Google come from `config/<flavor>.local.json`, which stays out of git;
copy `config/local.example.json`. Without that file notifications and Google sign-in are off and everything else works.
