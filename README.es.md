<p align="center">
  <img src="docs/assets/logo.svg" width="112" height="112" alt="Logo de NATIVE HUB">
</p>

<h1 align="center">NATIVE HUB</h1>

<p align="center"><a href="README.md">English</a> · <b>Español</b></p>

<p align="center">
  Launcher universal de recompilaciones y ports nativos de videojuegos para PC (Windows 10/11, 64 bits).<br>
  Tauri 2 + Rust + React + TypeScript + SQLite.
</p>

> **Versión 1.1.0.** Catálogo de ≈1.550 proyectos de 40 plataformas, releases
> en vivo, escáner de GitHub y GitLab con cola de revisión, sincronización con Recompendium,
> descargas oficiales con SHA-256, instalación con plan y adaptadores, actualizaciones que
> conservan partidas, comprobaciones automáticas cada 6 o 24 h, búsqueda y filtros, primer arranque
> guiado, catálogo siempre al día servido desde GitHub y adaptadores probados en CI.

## Qué hace

- **Catálogo fiable.** Qué juego tiene qué recompilación, decompilación o port nativo, y cuáles se pueden instalar de verdad (release oficial con ejecutable Windows). Cada dato lleva su origen y su fecha de comprobación.
- **Releases en vivo.** Comprueba GitHub, GitLab y Codeberg con la API oficial, ETag y control de cuota. Token de GitHub opcional, guardado en el Administrador de credenciales de Windows.
- **Descubrir proyectos nuevos.** Escáner de GitHub y GitLab y sincronización con Recompendium. Todo lo nuevo pasa por una cola de revisión; nada entra solo en el catálogo.
- **Descargar e instalar.** Solo desde la release oficial del propio proyecto, por HTTPS, con verificación SHA-256 cuando se publica. Antes de instalar enseña el plan; los instaladores externos solo se abren con tu confirmación.
- **Biblioteca y actualizaciones.** Ejecutar, cambiar el ejecutable, abrir la carpeta y desinstalar. Las actualizaciones conservan partidas y configuración, hacen copia de seguridad y se pueden deshacer.
- **Automatización.** Comprobación de releases y búsqueda de proyectos cada 6 h, cada 24 h o desactivada (Ajustes).

NATIVE HUB **no incluye ni descarga ROMs, ISOs, BIOS, firmware ni claves**. Solo localiza y valida los archivos que ya tienes.

## Instalar

Descarga el instalador `NATIVE.HUB_<versión>_x64-setup.exe` desde [Releases](../../releases). No está firmado, así que Windows SmartScreen puede avisar: pulsa «Más información» › «Ejecutar de todas formas». El instalador incluye el arranque de WebView2 si falta.

### Portable

Descarga `NATIVE-HUB_<versión>_x64-portable.zip`, descomprímelo donde quieras (también en un USB) y abre `NATIVE HUB.exe`. Como la carpeta trae un archivo llamado `portable`, todo se guarda junto al ejecutable: `data\` (base de datos, descargas y perfil de WebView) y `Games\`. Para usarlo como la versión instalada, borra el archivo `portable`. Necesita WebView2, que viene con Windows 11. El token opcional de GitHub sigue en el Administrador de credenciales del usuario de Windows.

### macOS

Descarga `NATIVE.HUB_<versión>_universal.dmg` (macOS 11 o posterior, Apple Silicon e Intel), ábrelo y arrastra NATIVE HUB a Aplicaciones. No está firmado con un Developer ID de Apple: la primera vez macOS puede negarse a abrirlo; ve a Ajustes del Sistema › Privacidad y seguridad y pulsa «Abrir igualmente» (o clic derecho en la app › Abrir).

En un Mac solo se instalan las versiones para macOS que publica cada proyecto (unas 350 del catálogo; para Intel, menos). Un Mac no puede abrir juegos de Windows, así que los proyectos que solo publican la versión de Windows aparecen como «Sin versión para Mac». NATIVE HUB elige la build de tu procesador: universal o Apple Silicon en los Mac con chip M (las de Intel solo si no hay otra, con Rosetta 2) y universal o Intel en los Mac con Intel. Instala ZIP, tar y `.dmg` (la imagen se monta en solo lectura, se copia la app y se desmonta; nada se ejecuta). Juegos en `~/Games/NATIVE HUB`; datos en `~/Library/Application Support/dev.nativehub.app`; token de GitHub en el llavero de macOS. «Añadir a Steam», Proton y la Steam Deck no están en la versión para Mac.

Datos de la app: `%APPDATA%\dev.nativehub.app` (base de datos) y `%LOCALAPPDATA%\dev.nativehub.app` (descargas). Juegos: `Documentos\NATIVE HUB` por defecto.

## Documentación

- [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md): análisis, arquitectura, riesgos, modelo de datos, adaptadores, seguridad, estructura de carpetas y detalle de cada fase. En inglés: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Desarrollo

| Herramienta | Para qué |
|---|---|
| Node.js y npm | Interfaz (Vite + React) |
| Rust (`rustup`) | Backend de Tauri |
| Microsoft C++ Build Tools + SDK de Windows | Enlazar el ejecutable en Windows |
| WebView2 | Motor de la interfaz (viene con Windows 11) |
| Xcode Command Line Tools (`xcode-select --install`) | Compilar en un Mac |

```powershell
npm install                 # dependencias
npm run dev                 # interfaz en el navegador: http://localhost:1420
npm run tauri dev           # app de escritorio (necesita Rust y C++ Build Tools)
npm run tauri build         # instalador NSIS en target\release\bundle\nsis (en un Mac: .app y .dmg en target/release/bundle)
npm run catalog:update      # reimporta Recompendium (catálogo JSON público + repositorio de datos) y comprueba releases en GitHub
npm run catalog:build       # solo une fuentes y comprueba lo no revisado en 12 h
npm run catalog:covers      # resuelve portadas y capturas de IGDB (necesita IGDB_CLIENT_ID / IGDB_CLIENT_SECRET)
npm run catalog:funding     # enlaces de donación del FUNDING.yml de cada repositorio («Apoyar al autor»)
npm test                    # pruebas del núcleo en Rust
npm run test:web            # pruebas de la interfaz (Vitest)
```

### Publicar una versión

Las releases las genera GitHub Actions (`.github/workflows/release.yml`):

1. Sube la versión en `package.json`, `src-tauri/tauri.conf.json` y `src-tauri/Cargo.toml`.
2. Escribe las notas en `docs/releases/v<versión>.md`. Su primer párrafo es el resumen que enseña la app al avisar de la actualización.
3. Sube un tag: `git tag v<versión> && git push origin v<versión>`.

El workflow pasa las pruebas del núcleo, genera el instalador firmado, `latest.json`, el ZIP portable, el AppImage y el `.dmg` universal de macOS, y lo deja todo en una release **borrador** con sus SHA-256. No llega a nadie hasta que publicas el borrador en GitHub. Necesita dos secretos del repositorio: `TAURI_SIGNING_PRIVATE_KEY` (el contenido de la clave privada del updater, que nunca va en el repo) y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (vacío si no tiene contraseña).

Cada push y cada PR pasa `.github/workflows/ci.yml`: pruebas del núcleo en Windows, Linux y macOS, lint, tipos y build de la interfaz, validación del catálogo y los adaptadores (`node scripts/check-catalog.mjs`) y comprobación de la app de escritorio en Windows, Linux y macOS.

Estructura: `src/` interfaz, `src-tauri/` app de escritorio, `crates/core/` núcleo en Rust (SQLite, releases, escáner, descargas, instalación, actualizaciones, sincronización), `catalog/` datos del catálogo y adaptadores, `scripts/` generación del catálogo.

## Historial

| Fase | Contenido |
|---|---|
| 1 | Interfaz, navegación, tema claro/oscuro, ficha con selector de proyecto |
| 2 | Catálogo de Recompendium + lista manual, SQLite, consolas y familias |
| 3 | Releases en vivo, escáner de GitHub, cola de revisión, token opcional |
| 4 | Descargas oficiales reanudables con SHA-256 |
| 5 | Instalación con plan, adaptadores, validación de archivos, biblioteca |
| 6 / 6.1 | Actualizaciones que conservan partidas; animación de inicio y paneles de progreso |
| 7 | Sincronización con Recompendium, escáner de GitLab, automatización |
| 0.2.1 | Interfaz en inglés (español disponible), versión portable con los datos junto al ejecutable |
| 0.3.0 | Portadas de IGDB, actualizaciones firmadas de la propia app desde GitHub Releases |
| 1.0.0 | Licencia MIT, catálogo servido desde GitHub, búsqueda y filtros, primer arranque guiado, errores claros y log copiable, adaptadores probados en CI, icono de la N |
| 1.1.0 | Los ZIP descargados se instalan solos y se borran; si el .exe no se puede descargar, se usa el ZIP |

## Licencias y atribución

- **Código.** El código fuente de NATIVE HUB está bajo [licencia MIT](LICENSE). Los datos del catálogo en `catalog/` no: conservan su propia licencia, abajo.
- **Catálogo.** Incluye datos de [Recompendium](https://recompendium.com) bajo licencia [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.es). Las recompilaciones, los ports, las decompilaciones y los mods salen de sus datos abiertos ([catalogo.json](https://recompendium.com/datos/catalogo.json), [documentación](https://recompendium.com/es/datos/)); su repositorio de datos ([Nio03/unricopie](https://github.com/Nio03/unricopie)) completa las estadísticas de GitHub y algunos campos que el JSON no trae. La app lee ese catálogo al arrancar como mucho una vez al día, con caché local y peticiones condicionales (ETag / Last-Modified), y lo nuevo pasa por la cola de revisión. El catálogo derivado (`catalog/`) se distribuye bajo esa misma licencia; ver [catalog/LICENSE.md](catalog/LICENSE.md).
- **Portadas.** Las portadas vienen de [IGDB](https://www.igdb.com). El catálogo guarda solo los identificadores de imagen de IGDB; la app descarga cada imagen de images.igdb.com la primera vez que se muestra y la guarda en caché local. Los juegos sin ID de IGDB usan la portada del catálogo de Recompendium (que también sale de IGDB), descargada una vez de recompendium.com. Las imágenes pertenecen a sus editores.
- **Proyectos enlazados.** Cada recompilación o port pertenece a sus autores y tiene su propia licencia; NATIVE HUB solo enlaza y descarga sus releases oficiales.
- **Nombres de juegos y consolas.** Son marcas de sus respectivos propietarios. NATIVE HUB no está afiliado a ninguno.
