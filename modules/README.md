> [!WARNING]
> **Experimental modules.** The module system is still being tested. Full compatibility across modules, providers and configurations has not been implemented. Installation, authentication or playback may fail. When reporting a problem, include the app version, module version and operating system. Remove tokens and personal data from logs.

# Music providers

Monochrome is enabled by default. Manage it in **Settings → Integrations → Music providers**. Each profile keeps its own preferences and optional HTTPS Streamer URL. On Windows, complete verification in the Monochrome window. Disabling the provider retains the saved credential. Sign out to remove it.

> [!WARNING]
> **Módulos en fase de pruebas.** Aún no se ha implementado la compatibilidad completa entre módulos, proveedores y configuraciones. Pueden producirse errores de instalación, autenticación o reproducción.

# Proveedores de música de Mochy Desktop

Monochrome viene integrado y activado por defecto. Puedes desactivarlo en **Ajustes → Integraciones → Proveedores de música**. Al abrir cada perfil se conservan sus preferencias y su servidor personalizado.

## Reproducción y búsquedas

La reproducción automática prueba las fuentes disponibles en este orden.

1. Monochrome
2. Navidrome
3. Navidrome secundario
4. Apple Music
5. YouTube Music

## Monochrome

El catálogo predeterminado de Conductor permite buscar sin sesión. En Windows, la verificación requiere Microsoft Edge WebView2 Runtime.

1. Abre Monochrome en **Ajustes → Integraciones** y pulsa **Verificar**, o reproduce un resultado de la sección Monochrome.
2. Completa la verificación oficial en la ventana de Mochy. Puedes volver a intentarlo si cierras la ventana o pasan tres minutos.
3. Comprueba que aparezca **Sesión activa**. Usa **Renovar** para repetir la verificación o **Cerrar sesión** para borrar la credencial del perfil en Windows.

Desactivar el proveedor conserva la credencial. Si no hay una sesión válida, la reproducción automática continúa con la siguiente fuente. Al seleccionar una canción de Monochrome, Mochy solicitará la verificación si es necesaria.

Si tienes un servidor compatible con Monochrome Streamer, introduce su URL HTTPS y pulsa Enter. Debe ofrecer `search/tracks?q=…&limit=10` y `track/{id}`. Las consultas se dirigirán a ese servidor sin enviar la sesión de Conductor. Borra el campo y pulsa Enter para volver a Conductor.

## Desarrollo

El adaptador se basa en [Monochrome](https://github.com/realidkroo/Mochy-Music/tree/main/modules/monochrome). Rust incluye el manifiesto al compilar.

Ejecuta `cargo test --manifest-path native/Cargo.toml --lib -- catalogs::` para probar los perfiles y la migración.
