---
# FEATURE-001 — Token Pagination (SEC-19)

## Summary
Added server-side pagination (`limit`/`offset`) to `GET /api/v1/tokens` list endpoint, completing the SEC-19 requirement for pagination across all four list endpoints (`targets`, `repositories`, `jobs`, `tokens`).

## Changes
### File Modified
- `src/api/tokens.rs`

### Implementation Details
1. **Added `ConsultaDelCable` struct** with:
   - `limit: Option<i64>` (default: 50, max: 200)
   - `offset: Option<i64>` (default: 0)
   - Validation via `paginacion()` method returning `(limit, offset)` or `400` error

2. **Updated `listado` function**:
   - Now accepts `Query(consulta): Query<ConsultaDelCable>`
   - Computes `(limite, desplazamiento) = consulta.paginacion()?`
   - Slices results with `.skip(desplazamiento).take(limite)`
   - Returns `Data::Paginated(PaginatedResponse::new(pagina, total, limite, desplazamiento))`

3. **Response Format** (new):
```json
{
  "status": 200,
  "message": "tokens listados",
  "data": {
    "items": [...],
    "total": 100,
    "limit": 50,
    "offset": 0,
    "next_page": 1
  }
}
```

### Validation Rules
- `limit`: 1–200 (inclusive), default 50
- `offset`: ≥ 0, default 0
- Invalid values return `400` with field-naming message

## Testing
- `el_listado_trae_identificador_nombre_scopes_fechas_y_estado` updated to verify pagination wrapper
- All token tests pass (12/12)

## Related
- SEC-19 (BAJO): Pagination for list endpoints
- Closes #168 (partial)