import { CatalogGrid } from '../components/CatalogGrid'
import { tr } from '../lib/i18n'

export function Search({ query }: { query: string }) {
  return (
    <main className="content">
      <div className="page-head">
        <h1 className="page-title">{tr('Resultados para', 'Results for')} {tr('«', '“')}{query}{tr('»', '”')}</h1>
      </div>
      <CatalogGrid filter={{ q: query.trim() || undefined }} showStatus
        empty={tr('No hay ningún juego con ese nombre. Prueba con otra palabra o con el nombre de la consola.', 'No game has that name. Try another word or the console name.')} />
    </main>
  )
}
