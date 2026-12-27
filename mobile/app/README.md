# Garda Lapangan

Field officer app: Flutter UI on top of the SDK in `../sdk`. Structure and naming rules: `docs/prd-garda-lapangan-flutter.md` §14.2.

- `make app/check`: every check of the app and the SDK
- `make app/bridge`: regenerate the Dart bridge after changing `garda-sdk-ffi`
- `make app/build/android`, `make app/build/ios`: release build

The API address is chosen at build time with `--dart-define=API_BASE_URL=...`.
