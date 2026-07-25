export function normalizeBasePath(value?: string): string {
  const trimmed = (value || '').trim()
  if (!trimmed) {
    return '/'
  }

  let path = trimmed
  if (!path.startsWith('/')) {
    path = `/${path}`
  }

  path = path.replace(/\/+$/, '')
  return path || '/'
}

export function toRouterBase(path: string): string {
  return `${normalizeBasePath(path)}/`
}

export function getAdminBasePath(): string {
  const configuredBase = document
    .querySelector<HTMLMetaElement>('meta[name="nehex-admin-base"]')
    ?.content

  return normalizeBasePath(configuredBase || import.meta.env.BASE_URL)
}
