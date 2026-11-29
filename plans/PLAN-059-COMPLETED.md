# PLAN-059 — Migrar el despliegue de co1 al compose SEC-06 (API + motor)

- Issue: #173 — SEC-06 (2/2): separar el privilegio del motor del de la API (cerrado, asignado a atareao).
- Fecha: 2026-11-29.
- Contexto: los backups de hoy fallan en co1. El contenedor `kesto` arranca con WARN «el motor de copias no puede hablar con el motor de contenedores ... el socket del motor de contenedores no existe: /run/kesto/motor.sock». El compose de co1 (`/home/lorenzo/docker/dockge/stacks/kesto/compose.yaml`, proyecto `kesto`, Dockge) es pre-SEC-06: un único servicio que monta `/var/run/docker.sock:ro` directamente en la API y no define `kesto-motor` ni el volumen `kesto_ipc`. El panel funciona; los jobs que vuelcan contenedores fallan.

## Objetivos

1. G1 — La API (`kesto`) deja de montar `/var/run/docker.sock`; pasa a hablar por el IPC del volumen `kesto_ipc` con `KESTO_MOTOR_SOCKET=/run/kesto/motor.sock`.
2. G2 — Nuevo servicio `kesto-motor` (`entrypoint: ["/app/kesto-motor"]`) con `/var/run/docker.sock:/var/run/docker.sock:ro`, `group_add: ["999"]` (gid real de `docker` en co1), `KESTO_API_UID=10001`, y las mismas variables `KESTO_BACKUP_ROOT`, `KESTO_STOP_CONTAINERS` y ruta IPC que la API.
3. G3 — Conservar la BD (volumen `kesto_data`), la red externa `proxy`, las labels Traefik (`Host(${FQDN})`, entrypoint https, puerto 8080), el fichero `.env` (root:600, 333 B, no legible por lorenzo) y todos los secretos. No montar `/var/www` ni `/etc/nginx`: no existen en co1.
4. G4 — Validar `docker compose config` con `sudo -n` sin imprimir secretos, aplicar con copia de seguridad del compose, verificar el socket IPC y relanzar los jobs fallidos de hoy.
5. G5 — Documentar en `docs/FEATURE-059-migracion-co1-motor.md`, marcar el plan completado renombrándolo a `plans/PLAN-059-COMPLETED.md` y actualizar `HANDOFF.md`.

## Mapa arquitectónico

`co1:/home/lorenzo/docker/dockge/stacks/kesto/compose.yaml` → redes `proxy` (external) · volúmenes `kesto_data` + `kesto_ipc` · contenedor `kesto` (uid/gid 10001, sin socket del daemon) → `MotorClient` → `/run/kesto/motor.sock` → contenedor `kesto-motor` → `bollard` → `/var/run/docker.sock:ro`.

Canon de referencia: `compose.yaml` (§8 del SRS), `openspec/specs/deploy/spec.md` y `openspec/specs/motor-ipc/spec.md`. Ya están aprobados: NO hace falta un delta OpenSpec nuevo; este plan es la aplicación de esa spec al despliegue real de co1.

## Tareas atómicas

- [x] T1 — Plan: este fichero.
- [x] T2 — `@docker-expert`: generar el compose adaptado SOLO en `/tmp/opencode/kesto-co1-compose/compose.yaml` (no tocar producción). Partir del compose actual de co1 y añadir lo que falta según el canon: servicio `kesto-motor`, volumen `kesto_ipc`, `KESTO_API_UID`, `KESTO_MOTOR_SOCKET`, `KESTO_BACKUP_ROOT`, `KESTO_STOP_CONTAINERS`, `env_file: .env`, `group_add` en el motor. Quitar el montaje del socket Docker de la API. Mantener `container_name: kesto`, labels Traefik, red `proxy` y el volumen de datos con clave que resuelva a `kesto_data`.
- [x] T3 — Validación: `sudo -n docker compose -f /tmp/opencode/kesto-co1-compose/compose.yaml config` en el directorio de co1 (sin mostrar secretos) y auditoría del compose por `@docker-expert`.
- [x] T4 — Aplicación: en co1, `cp -p /home/lorenzo/docker/dockge/stacks/kesto/compose.yaml /home/lorenzo/docker/dockge/stacks/kesto/compose.yaml.bak-20261129`, copiar el compose validado y ejecutar `docker compose up -d` desde ese directorio (recrea `kesto`, crea `kesto-motor`).
- [x] T5 — Verificación: `docker ps` con ambos contenedores arriba; `docker exec kesto test -S /run/kesto/motor.sock`; `docker exec kesto-motor test -r /var/run/docker.sock`; logs sin el WARN del arranque; relanzar los jobs fallidos del 2026-11-29 y confirmar snapshot correcto en el repositorio S3.
- [x] T6 — Documentación y cierre: `docs/FEATURE-059-migracion-co1-motor.md`, renombrar el plan a `plans/PLAN-059-COMPLETED.md` y actualizar `HANDOFF.md`.

## Rollback

Restaurar `compose.yaml.bak-20261129` y ejecutar `docker compose up -d kesto`. La BD no se toca en ningún caso: vive en `kesto_data`.
