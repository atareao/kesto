# FEATURE-059 — Migración del despliegue de co1 a la separación de privilegios SEC-06

- Issue: #173 (SEC-06 2/2) · Plan: `plans/PLAN-059-COMPLETED.md` · Fecha: 2026-11-29.

## Qué es

Corrección operacional de los backups fallidos de hoy en el host `co1`. La causa inmediata no era un bug del motor: el despliegue de `v0.19.2` había levantado solo el servicio `kesto` desde un compose **pre-SEC-06** que daba a la API el socket del daemon y no definía el proceso privilegiado `kesto-motor`. Al no existir `/run/kesto/motor.sock`, los 7 jobs de las 04:00 UTC fallaron con `el socket del motor de contenedores no existe: /run/kesto/motor.sock`.

## Ficheros implicados (en co1)

- `/home/lorenzo/docker/dockge/stacks/kesto/compose.yaml` — migrado a dos servicios (`kesto`, `kesto-motor`) más un init one-shot (`kesto-ipc-init`); backups `.bak-20261129`.
- Siete compose de fuentes, con `.bak-20261129` cada uno: `webs/martaprat.es/compose.yml` (servicio `mariadb`), `webs/lorenzocarbonell.com/compose.yml` (`mariadb`), `dockge/stacks/laeradelasdistros/compose.yaml` (`ledld_mariadb`), `dockge/stacks/wakapi/compose.yaml` (`db`), `dockge/stacks/oxicloud/compose.yaml` (`oxicloud_db`), `dockge/stacks/miniflux/compose.yaml` (`miniflux_db`) y `dockge/stacks/gitea/compose.yaml` (`db`). En los siete se añadió `io.kesto.backup-source=true`.
- En el repo no cambió código: se aplicó lo ya especificado en `openspec/specs/deploy/spec.md` y `openspec/specs/motor-ipc/spec.md`.

## Cómo funciona

`kesto` (uid/gid 10001) ya no monta `/var/run/docker.sock`: entrega órdenes por el socket IPC de `kesto_ipc` (`KESTO_MOTOR_SOCKET=/run/kesto/motor.sock`). `kesto-motor` es el único que monta el socket del daemon `:ro`, con `group_add: ["999"]` (gid real de `docker` en co1), `KESTO_API_UID=10001`, `network_mode: none` y sin secretos ni red `proxy`. El binario `kesto-motor` ya estaba en la imagen `ghcr.io/atareao/kesto:latest`.

Dos detalles que el canon no hacía explícitos en este host:

1. Docker creó `kesto_ipc` como `root:root 755` y el motor (10001) no podía enlazar el socket: `Permission denied (os error 13)`. Se añadió `kesto-ipc-init`, one-shot con `user: "0:0"`, `cap_drop: ALL` + `cap_add: [CHOWN]`, `no-new-privileges`, que hace `chown 10001:10001 /run/kesto`; el motor espera `service_completed_successfully`.
2. El motor heredó el `HEALTHCHECK` de la imagen (`curl http://127.0.0.1:8080/api/v1/health`), incompatible con `network_mode: none`. Se sustituyó por `test -S /run/kesto/motor.sock` (interval 10s, timeout 3s, retries 3, start_period 5s). Ambos servicios quedaron `healthy`.

Con el IPC operativo apareció el segundo bloqueo: los targets no llevaban la etiqueta de opt-in SEC-06 y el motor rechazaba el `exec` (`el contenedor ... no se declara fuente de copia`). Se etiquetaron los 7 servicios y se recrearon uno a uno con `up -d --no-deps`.

## Variables/config

- `KESTO_MOTOR_SOCKET=/run/kesto/motor.sock` en API y motor.
- `KESTO_API_UID=10001` solo en el motor.
- `KESTO_BACKUP_ROOT=/backup_sources` y `KESTO_STOP_CONTAINERS=${KESTO_STOP_CONTAINERS:-}` con el mismo valor en ambos. `/backup_sources` no está montado: no existen `/var/www` ni `/etc/nginx` en co1, así que los targets `directory` no están disponibles; no afecta a los 7 targets de base de datos.
- `DOCKER_GID`/`group_add: 999` en el motor.
- Volúmenes: `kesto_data` (BD, nombre explícito para no crear `kesto_kesto_data`) y `kesto_ipc`.
- `.env` de co1 (root:600) intacto: `KESTO_MASTER_KEY`, `KESTO_SECRET`, `OIDC_*` y `FQDN`.

## Cómo desplegar / verificar

`sudo -n docker compose -p kesto config -q` y `sudo -n docker compose -p kesto up -d` desde el directorio del stack. Comprobación: ambos contenedores `healthy`, `docker exec kesto test -S /run/kesto/motor.sock`, `docker inspect kesto-motor` con `restarts=0`, y `docker inspect <contenedor fuente>` con `io.kesto.backup-source=true`.

## Decisiones y follow-ups

- Referencia al issue #173 en lugar de crear uno nuevo.
- Sin delta OpenSpec: la spec SEC-06 ya estaba aprobada; esto es su aplicación al despliegue real.
- Rollback: restaurar los `.bak-20261129` y `docker compose up -d`. La BD nunca setocó: sigue en `kesto_data`.
- Los avisos `pg_dump: connection to socket /var/run/postgresql/.s.PGSQL.5432 failed` son del detector de dedup, que degrada a subida completa; no son la causa del fallo.
- Seguimiento: verificar que los 7 jobs relanzados desde el panel terminan en `success` con `snapshot_id`.
