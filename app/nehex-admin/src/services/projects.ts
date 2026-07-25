import { adminFetch } from '@/services/admin-api'

export type ProjectItem = {
  id: number
  version: string
  title: string
  cover?: string | null
  category?: string | null
  description?: string | null
  content?: string | null
  tech_stack?: string | null
  project_url?: string | null
  github_url?: string | null
  sort: number
  status: number
  create_time: string
  update_time: string
}

type ProjectListResponse = {
  data: ProjectItem[]
}

type ProjectDetailResponse = {
  data: ProjectItem
}

export type ProjectUpsertPayload = {
  expected_version?: string
  title: string
  cover?: string | null
  category?: string | null
  description?: string | null
  content?: string | null
  tech_stack?: string | null
  project_url?: string | null
  github_url?: string | null
  sort: number
  status: number
}

const projectVersions = new Map<number, string>()
const rememberProject = (item: ProjectItem) => {
  if (item?.id && item.version) projectVersions.set(item.id, item.version)
  return item
}

async function parseJson<T>(response: Response): Promise<T> {
  return await response.json() as T
}

export async function fetchProjects(): Promise<ProjectItem[]> {
  const response = await adminFetch('/admin-api/projects', {
    method: 'GET',
  })

  const payload = await parseJson<ProjectListResponse>(response)
  if (!Array.isArray(payload?.data)) {
    throw new Error('Unexpected projects response format')
  }

  payload.data.forEach(rememberProject)
  return payload.data
}

export async function fetchProjectById(projectId: number): Promise<ProjectItem> {
  const response = await adminFetch(`/admin-api/projects/${projectId}`, {
    method: 'GET',
  })

  const payload = await parseJson<ProjectDetailResponse>(response)
  if (!payload?.data) {
    throw new Error('Unexpected project detail response format')
  }

  return rememberProject(payload.data)
}

export async function createProject(payload: ProjectUpsertPayload): Promise<ProjectItem> {
  const response = await adminFetch('/admin-api/projects', {
    method: 'POST',
    body: JSON.stringify(payload),
  })

  const result = await parseJson<ProjectDetailResponse>(response)
  if (!result?.data) {
    throw new Error('Unexpected create project response format')
  }
  return rememberProject(result.data)
}

export async function updateProject(projectId: number, payload: ProjectUpsertPayload): Promise<ProjectItem> {
  const response = await adminFetch(`/admin-api/projects/${projectId}`, {
    method: 'PUT',
    body: JSON.stringify({ ...payload, expected_version: payload.expected_version || projectVersions.get(projectId) }),
  })

  const result = await parseJson<ProjectDetailResponse>(response)
  if (!result?.data) {
    throw new Error('Unexpected update project response format')
  }
  return rememberProject(result.data)
}

export async function deleteProject(projectId: number): Promise<void> {
  await adminFetch(`/admin-api/projects/${projectId}`, {
    method: 'DELETE',
  })
}
