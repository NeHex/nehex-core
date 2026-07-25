import http from 'node:http'

const port = Number.parseInt(process.env.PORT || '8080', 10)

function send(res, status, payload) {
  const body = JSON.stringify(payload)
  res.writeHead(status, {
    'content-type': 'application/json',
    'content-length': Buffer.byteLength(body),
  })
  res.end(body)
}

http.createServer((req, res) => {
  if (req.method === 'GET' && req.url === '/health') {
    send(res, 200, { status: 'ok' })
    return
  }
  if (req.method === 'GET' && (req.url === '/' || req.url === '/kuma')) {
    send(res, 200, ['hello,welcome to Kuma API; Visite: https://github.com/nehex/kuma-api'])
    return
  }
  const kumaMatch = req.method === 'GET'
    ? req.url?.match(/^\/kuma\/([a-z0-9_-]+)\/([^/?#]+)$/i)
    : null
  if (kumaMatch) {
    const [, provider, movieId] = kumaMatch
    send(res, 200, {
      [provider]: {
        title: `Mock movie ${decodeURIComponent(movieId)}`,
        cover: 'https://example.test/mock-cover.jpg',
        years: '2026',
        score: '9.0',
        desc: 'Mock Kuma movie response',
        url: `https://example.test/movies/${encodeURIComponent(movieId)}`,
      },
    })
    return
  }
  if (req.method !== 'POST') {
    send(res, 404, { error: { message: 'not found' } })
    return
  }

  let body = ''
  req.setEncoding('utf8')
  req.on('data', chunk => {
    body += chunk
    if (body.length > 1024 * 1024) req.destroy()
  })
  req.on('end', () => {
    let payload
    try {
      payload = JSON.parse(body || '{}')
    } catch {
      send(res, 400, { error: { message: 'invalid JSON' } })
      return
    }
    const prompt = JSON.stringify(payload.messages || [])
    if (prompt.includes('[mock:fail]')) {
      send(res, 503, { error: { message: 'mock provider unavailable' } })
      return
    }
    if (req.url === '/v1/messages') {
      send(res, 200, { content: [{ type: 'text', text: 'Mock article summary' }] })
      return
    }
    if (req.url === '/v1/chat/completions' || req.url === '/chat/completions') {
      send(res, 200, {
        choices: [{ message: { role: 'assistant', content: 'Mock article summary' } }],
      })
      return
    }
    send(res, 404, { error: { message: 'unsupported mock endpoint' } })
  })
}).listen(port, '0.0.0.0', () => {
  process.stdout.write(`AI mock listening on ${port}\n`)
})
