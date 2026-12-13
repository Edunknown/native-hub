import { useCallback, useState } from 'react'
import { CatalogProvider } from './app/catalog'
import { Splash } from './app/Splash'
import { TaskProvider } from './app/task'
import { AppUpdateProvider } from './app/appUpdate'
import { DownloadsProvider } from './app/downloads'
import { LibraryProvider } from './app/library'
import { LiveProvider } from './app/live'
import { NavProvider, useNav } from './app/nav'
import { Shell } from './app/Shell'
import { Welcome } from './app/Welcome'
import { WhatsNew } from './app/WhatsNew'
import { useTheme } from './app/theme'
import { Review } from './views/Review'
import { tr } from './lib/i18n'
import { Discover } from './views/Discover'
import { GameView } from './views/GameView'
import { Downloads } from './views/Downloads'
import { Library } from './views/Library'
import { Updates } from './views/Updates'
import { Search } from './views/Search'
import { Settings } from './views/Settings'
import { Mods } from './views/Mods'
import { ModView } from './views/ModView'

function Router({ theme, setTheme }: ReturnType<typeof useTheme>) {
  const { view } = useNav()
  switch (view.name) {
    case 'home': case 'library': return <Library />
    case 'discover': return <Discover key={view.platform ?? ''} platform={view.platform} />
    case 'consoles': return <Discover key={view.platform ?? ''} platform={view.platform} />
    case 'review': return <main className="content"><div className="page-head"><h1 className="page-title">{tr('Proyectos por revisar', 'Projects to review')}</h1></div><Review /></main>
    case 'updates': return <Updates />
    case 'downloads': return <Downloads />
    case 'settings': return <Settings theme={theme} setTheme={setTheme} />
    case 'game': return <GameView slug={view.slug} project={view.project} openUpdate={view.update} />
    case 'search': return <Search query={view.query} />
    case 'mods': return <Mods key={view.game ?? ''} game={view.game} />
    case 'mod': return <ModView slug={view.slug} />
  }
}

export default function App() {
  const t = useTheme()
  const [ready, setReady] = useState(false)
  const [splash, setSplash] = useState(true)
  const onReady = useCallback(() => setReady(true), [])
  const onSplashDone = useCallback(() => setSplash(false), [])
  return (
    <>
    {splash && <Splash ready={ready} onDone={onSplashDone} />}
    <TaskProvider>
    <AppUpdateProvider>
    <CatalogProvider onReady={onReady}>
      <LiveProvider>
      <DownloadsProvider>
      <LibraryProvider>
      <NavProvider>
        <Shell>
          <Router {...t} />
        </Shell>
        <Welcome theme={t.theme} setTheme={t.setTheme} />
        <WhatsNew />
      </NavProvider>
      </LibraryProvider>
      </DownloadsProvider>
      </LiveProvider>
    </CatalogProvider>
    </AppUpdateProvider>
    </TaskProvider>
    </>
  )
}
