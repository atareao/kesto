# ci Specification

## Purpose
TBD - created by archiving change 2026-11-25-chrono-migration. Update Purpose after archive.

## Requirements

### Requirement: Matriz CI sin excepciones nuevas

La matriz CI debe incluir `time` o `jiff` como crates, sin `chrono` ni `chrono-tz`, y cada job debe ejecutar `cargo fmt`, `cargo clippy`, `cargo test --locked --workspace` y `cargo deny --workspace check`. Se retira `RUSTSEC-2026-0555` y `RUSTSEC-2026-0543` se mantiene documentada por la cadena FTP inherente a `rustic_backend 0.7.0` (`suppaftp → opendal-service-ftp → opendal → rustic_backend`), que explica por qué `chrono` sigue en el grafo sin ser dependencia directa.

#### Scenario: CI verde con solo la excepción 0543 documentada

- **GIVEN** un push a la rama `feature/chrono-migration`.
- **WHEN** el workflow CI se ejecuta.
- **THEN** el job de CI pasa sin errores y `cargo deny --workspace check` no muestra excepciones nuevas: solo `RUSTSEC-2026-0543`, documentada por la cadena FTP inherente a `rustic_backend`; `RUSTSEC-2026-0555` ha desaparecido.

#### Scenario: Excepción FTP justificada en deny.toml

- **GIVEN** que `chrono` sigue presente vía la cadena FTP inherente a `rustic_backend 0.7.0` (`suppaftp → opendal-service-ftp → opendal → rustic_backend`).
- **WHEN** se ejecuta `cargo deny --workspace check`.
- **THEN** la excepción `RUSTSEC-2026-0543` se mantiene en `deny.toml` con justificación clara de que `chrono` ya no es dependencia directa y de que no puede eliminarse por features.

### Requirement: Toda acción de GitHub Actions está fijada a un SHA de commit

Cada directiva `uses:` de los workflows (`.github/workflows/*.yml` y `*.yaml`) SHALL referenciar la acción por un SHA de commit completo de 40 caracteres hexadecimales, seguido opcionalmente del comentario con el tag original (`owner/repo@<sha40>  # <tag>`). NO SHALL aceptarse un tag o una rama móvil (`@v4`, `@main`, `@master`) ni un SHA corto: un tag se puede retagüear a código malicioso y un short SHA es ambiguo.

Las acciones locales por ruta (`uses: ./.github/actions/...`) quedan excluidas de la comprobación. La puerta SHALL ejecutarse en `just check-all` y en CI y SHALL fallar, con código distinto de cero y la lista de ofensores, cuando encuentre un `uses:` sin SHA de 40 hex. El pin NO SHALL cambiar el comportamiento de los pasos: mismo código y misma versión que el tag original.

#### Scenario: Workflow con todas las acciones pinedas
- **GIVEN** un archivo `.github/workflows/ci.yml`
- **WHEN** se inspecciona cada paso `uses:`
- **THEN** cada uno SHALL tener la forma `owner/repo@<sha40>  # <tag>`
- **AND** la referencia SHALL casar con `^[0-9a-f]{40}$`

#### Scenario: Una acción local por ruta no se toca
- **GIVEN** `uses: ./.github/actions/minha-action`
- **WHEN** se ejecuta la comprobación
- **THEN** esa directiva SHALL quedar excluida
- **AND** NO SHALL hacer fallar la puerta

#### Scenario: Un tag móvil o un SHA corto hace fallar la puerta
- **GIVEN** un workflow con `uses: actions/checkout@v4` y otro con `uses: actions/checkout@abc123`
- **WHEN** se ejecuta la comprobación automática
- **THEN** SHALL fallar con código distinto de cero
- **AND** SHALL reportar el archivo, la línea y el `uses:` ofensivo
- **AND** el mensaje SHALL indicar que `uses` debe fijarse a un SHA de commit de 40 caracteres

#### Scenario: El pin no altera el comportamiento
- **GIVEN** el pin a SHA aplicado en todos los workflows
- **WHEN** el workflow se ejecuta en CI
- **THEN** los pasos SHALL comportarse igual que con el tag original
- **AND** NO SHALL haber regresiones en tests, build, release ni escaneos de seguridad
