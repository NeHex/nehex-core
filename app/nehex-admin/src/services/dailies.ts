import { adminFetch } from '@/services/admin-api'

export type DailyItem = {
  id: number
  version: string
  title: string
  content?: string | null
  create_time: string
  weather?: string | null
  daily_type?: string
  kuma_movie_id?: number | null
  movie?: {
    id: number
    provider: string
    movie_id: string
    watch_status: string
    cover: string
    title: string
    years: string
    score?: string | null
    url: string
  } | null
  movie_title?: string | null
  movie_cover?: string | null
}

type DailyListResponse = {
  data: DailyItem[]
}

type DailyDetailResponse = {
  data: DailyItem
}

export type DailyUpsertPayload = {
  expected_version?: string
  title: string
  content?: string | null
  weather?: string | null
  daily_type?: string | null
  kuma_movie_id?: number | null
}

const dailyVersions = new Map<number, string>()

function rememberDaily(item: DailyItem): DailyItem {
  if (item?.id && item.version) dailyVersions.set(item.id, item.version)
  return item
}

async function parseJson<T>(response: Response): Promise<T> {
  return await response.json() as T
}

export async function fetchDailies(): Promise<DailyItem[]> {
  const response = await adminFetch('/admin-api/dailies', {
    method: 'GET',
  })

  const payload = await parseJson<DailyListResponse>(response)
  if (!Array.isArray(payload?.data)) {
    throw new Error('Unexpected dailies response format')
  }

  return payload.data.map(rememberDaily)
}

export async function fetchDailyById(dailyId: number): Promise<DailyItem> {
  const response = await adminFetch(`/admin-api/dailies/${dailyId}`, {
    method: 'GET',
  })

  const payload = await parseJson<DailyDetailResponse>(response)
  if (!payload?.data) {
    throw new Error('Unexpected daily detail response format')
  }

  return rememberDaily(payload.data)
}

export async function createDaily(payload: DailyUpsertPayload): Promise<DailyItem> {
  const response = await adminFetch('/admin-api/dailies', {
    method: 'POST',
    body: JSON.stringify(payload),
  })
  const result = await parseJson<DailyDetailResponse>(response)
  if (!result?.data) {
    throw new Error('Unexpected create daily response format')
  }
  return rememberDaily(result.data)
}

export async function updateDaily(dailyId: number, payload: DailyUpsertPayload): Promise<DailyItem> {
  const response = await adminFetch(`/admin-api/dailies/${dailyId}`, {
    method: 'PUT',
    body: JSON.stringify({ ...payload, expected_version: payload.expected_version || dailyVersions.get(dailyId) }),
  })
  const result = await parseJson<DailyDetailResponse>(response)
  if (!result?.data) {
    throw new Error('Unexpected update daily response format')
  }
  return rememberDaily(result.data)
}

export async function deleteDaily(dailyId: number): Promise<void> {
  await adminFetch(`/admin-api/dailies/${dailyId}`, {
    method: 'DELETE',
  })
  dailyVersions.delete(dailyId)
}
