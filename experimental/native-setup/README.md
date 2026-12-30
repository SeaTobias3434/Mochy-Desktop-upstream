# Mochy Desktop 1.0.9 — adaptación nativa, fase 1 (vista previa)
 
**Estado:** código para prototipo visual en Rust. No es todavía un instalador, no borra archivos, no modifica el registro de Windows, no inicia el reproductor ni requiere WebView2. No afirmar que una instalación real terminó. El código Rust aún no se ha compilado en este entorno.
 
## Qué se conserva
- Material original extraído internamente del ejecutable 1.0.9 facilitado por Tobías: mascota, logo, tipografía y traducciones completas.
- Paleta oscura, ventana de 960×560, pasos, diseño multilingüe, animaciones y confeti solo al terminar la vista de instalación.
- Cinco pasos: idioma (inglés inicial), gráficos (Balanced / High performance / Compatibility), opciones (ubicación, acceso directo, inicio automático), avance (simulado), finalizar.
- Vista previa de desinstalador: datos conservados por defecto, confirmación adicional de purga, cancelación antes de la etapa crítica, despedida sin confeti.
- Se pueden probar todos los flujos visuales, pero no instala ni elimina el programa o la biblioteca. Los porcentajes son expresamente de demostración; la recomendación gráfica es manual en la demo.
 
## Compilar y probar en Windows
Requisitos: Rust estable con Cargo y toolchain MSVC de Windows x64, Visual Studio Build Tools con herramientas C++, Python, fontTools y FFmpeg. Ejecuta en PowerShell desde esta carpeta:
 
```powershell
python -m pip install fonttools
python prepare_assets.py
cargo test
cargo build --release
.\target\release\mochy-native-setup-preview.exe
.\target\release\mochy-native-setup-preview.exe --uninstall-preview --locale=es-419
.\target\release\mochy-native-setup-preview.exe --reduced-motion
```
 
El prototipo usa egui/eframe + OpenGL nativo como camino de validación visual; no equivale al motor WGPU 30 del reproductor. La integración definitiva deberá revisar la compatibilidad de hardware y decidir si se utiliza el motor WGPU compartido o un renderizador nativo separado con fallback.
 
## Qué falta para un instalador real
Mantener como base la rama `feat/bento-monochrome-1.0.9`, no sobreescribir main, y trasladar gradualmente el motor de los kits Windows:
 
1. Comparar el código de la rama con el binario exacto 1.0.9; no asumir que una compilación posterior sea idéntica. Conservar el reproductor, MCP, archivos de iconos, perfiles gráficos y preferencias. No modificar autenticaciones existentes hasta confirmar su equivalencia con Wry de 2.0.0.
2. Portar las operaciones C# de instalación: ubicación validada y sin enlaces/reparse inesperados, progreso por bytes reales, SHA-256 de componentes, carpeta temporal, commit y rollback, accesos directos, registro de desinstalación y arranque opcional, conservar idioma y preferencias de actualizaciones.
3. Portar el desinstalador: inventario/manifiesto verificable, comprobar archivos protegidos, bloqueo si Mochy está abierto, exclusión de música y archivos ajenos, selección de datos explícita y doble confirmación, resultado real de la eliminación. No delegar en un comando destructivo genérico.
4. Adaptar la integración de video YouTube: en el ejecutable original el reproductor flotante utiliza un ayudante .NET + WebView2 para mostrar el iframe de YouTube. Decisión aprobada: conservar el panel de YouTube y las autenticaciones como integraciones opcionales con WebView2. La aplicación y el instalador no deben exigir el runtime al arrancar; el usuario debe recibir un aviso claro si abre una integración opcional que lo requiere. No retirar funciones. Las autenticaciones mantienen el motor de la 2.0.0.
5. Construir el ejecutable Windows y validar la UI en distintas escalas/DPI, los cinco idiomas, máquinas físicas con GPU antigua, instalación limpia y actualización, errores, rollback, cancelación, reinicio, registro y eliminación.
6. Verificar arranque sin WebView2 y dependencia opcional solo para integraciones aprobadas; probar el mismo reproductor con los perfiles gráficos existentes. No distribuir una release oficial antes de completar estas verificaciones.
 
## Licencias y atribuciones
El prototipo reutiliza assets y textos del ejecutable provisto por el colaborador del proyecto. Se incluyen textos de licencia de las fuentes originales.

## GitHub Actions
La configuración experimental compila solo la vista previa en Windows x64, ejecuta las pruebas de Rust, comprueba PE32+ nativo (sin CLR) y sube un artefacto temporal; no crea releases ni modifica main.
