# Changes pausados

Aquí viven los change proposals de OpenSpec que están **aparcados**: siguen siendo
trabajo pendiente, pero no se van a retomar en el corto plazo.

## Convención

- Un change pausado se guarda en `openspec/paused/<nombre>/`, con toda su
  estructura (`proposal.md`, `tasks.md`, `specs/`, `README.md`).
- **No cuenta** para `openspec list` ni para `just check-spec`: la puerta del
  protocolo busca `openspec/changes/*/proposal.md` y un change pausado está fuera
  de `openspec/changes/`. Así, un aparcado no finge que hay trabajo en curso.

  Vive **fuera** de `openspec/changes/` a propósito: OpenSpec 1.13.2 lista
  cualquier subdirectorio de `changes/` —solo excluye `archive`, y los
  directorios ocultos también aparecen—, así que un `changes/paused/` se
  presentaría como un change activo («No tasks» o «not a change»).

- Para **retomarlo**, muévelo de vuelta a `<nombre>` con `git mv`:

  ```bash
  git mv openspec/paused/<nombre> openspec/changes/<nombre>
  ```

  y actualiza su `README.md` (quita la sección `## Estado: PAUSADO`).
- Si un change pausado deja de tener sentido, se descarta con `git rm -r`
  sobre su directorio.

## Aparcados

| Change | Dueño | Motivo |
|---|---|---|
| `2026-11-25-arm64-build` | [#129](https://github.com/atareao/kesto/issues/129) | El build arm64 se pausó por decisión de infraestructura. Se retoma desde el issue. |
