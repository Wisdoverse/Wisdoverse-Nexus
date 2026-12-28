import { expect, test } from '@playwright/test'

test.describe('Auth + Rooms flow', () => {
  test('user can sign in with a validated token and load the empty rooms page', async ({ page }) => {
    let sessionAuthorization: string | undefined
    let roomsAuthorization: string | undefined

    await page.route('**/api/v1/auth/session', async (route) => {
      sessionAuthorization = route.request().headers().authorization
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          memberId: 'member-1',
          memberType: 'human',
          expiresAt: Date.now() + 60_000,
          refreshSupported: false,
        }),
      })
    })

    await page.route('**/api/v1/rooms', async (route) => {
      if (route.request().method() === 'GET') {
        roomsAuthorization = route.request().headers().authorization
        await route.fulfill({
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify({ rooms: [], total: 0 }),
        })
        return
      }

      await route.continue()
    })

    await page.goto('/login')

    await expect(page.getByLabel('Token')).toBeVisible()
    await expect(page.getByLabel('Member ID')).toHaveCount(0)
    await page.getByLabel('Token').fill('test-token')
    await page.getByRole('button', { name: 'Sign in' }).click()

    await expect(page).toHaveURL(/\/app\/rooms/)
    await expect(page.getByRole('heading', { name: 'Rooms' })).toBeVisible()
    await expect(page.getByText('No rooms yet. Create one to get started!')).toBeVisible()
    expect(sessionAuthorization).toBe('Bearer test-token')
    expect(roomsAuthorization).toBe('Bearer test-token')
  })

  test('invalid token stays on the login page and shows an error', async ({ page }) => {
    let sessionAuthorization: string | undefined
    let roomsRequested = false

    await page.route('**/api/v1/auth/session', async (route) => {
      sessionAuthorization = route.request().headers().authorization
      await route.fulfill({
        status: 401,
        contentType: 'application/json',
        body: JSON.stringify({ error: 'Invalid token' }),
      })
    })

    await page.route('**/api/v1/rooms', async (route) => {
      roomsRequested = true
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ rooms: [], total: 0 }),
      })
    })

    await page.goto('/login')
    await expect(page.getByLabel('Member ID')).toHaveCount(0)
    await page.getByLabel('Token').fill('invalid-token')
    await page.getByRole('button', { name: 'Sign in' }).click()

    await expect(page).toHaveURL(/\/login$/)
    await expect(page.getByText('Login failed. Please check your credentials.')).toBeVisible()
    expect(sessionAuthorization).toBe('Bearer invalid-token')
    expect(roomsRequested).toBe(false)
  })

  test('room controls and member details are reachable on a narrow screen', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 })

    const member = {
      id: 'member-1',
      name: 'Ada Test',
      email: 'member.with.a.long.address.for.project.reviews@example.test',
      role: 'member',
      joinedAt: '2025-01-15T12:00:00Z',
    }
    await page.route('**/api/v1/auth/session', (route) => route.fulfill({
      json: {
        memberId: member.id,
        user: { id: member.id, email: member.email },
        memberType: 'human',
        expiresAt: Date.now() + 60_000,
        refreshSupported: false,
      },
    }))
    await page.route('**/api/v1/rooms', (route) => route.fulfill({ json: { rooms: [], total: 0 } }))
    await page.route('**/api/v1/members', (route) => route.fulfill({ json: [member] }))

    await page.goto('/login')
    await page.getByLabel('Token').fill('test-token')
    await page.getByRole('button', { name: 'Sign in' }).click()
    await expect(page.getByText('No rooms yet. Create one to get started!')).toBeVisible()
    const createRoom = page.getByRole('button', { name: 'Create Room' })
    const roomName = page.getByPlaceholder('Room name')
    await createRoom.click()

    const navigation = page.getByRole('navigation')
    await Promise.all([
      ...['Rooms', 'Members', 'Search'].map((name) => navigation.getByRole('link', { name })),
      roomName,
      page.getByRole('button', { name: 'Create', exact: true }),
      page.getByRole('button', { name: 'Cancel' }),
      page.getByRole('button', { name: 'Logout' }),
    ].map((control) => expect(control).toBeInViewport({ ratio: 1 })))

    await page.keyboard.press('Tab')
    await expect(roomName).toBeFocused()
    await expect(roomName).not.toHaveCSS('outline-style', 'none')
    await expect(roomName).not.toHaveCSS('outline-width', '0px')

    await page.keyboard.press('Shift+Tab')
    await expect(createRoom).toBeFocused()
    await expect(createRoom).not.toHaveCSS('outline-style', 'none')
    await expect(createRoom).not.toHaveCSS('outline-width', '0px')

    await navigation.getByRole('link', { name: 'Members' }).click()
    const cells = page.getByRole('cell')
    await expect(cells).toHaveCount(4)
    for (const width of [390, 320, 768, 769]) {
      await page.setViewportSize({ width, height: 844 })
      for (const cell of await cells.all()) {
        await expect(cell).toBeInViewport({ ratio: 1 })
      }
    }
  })
})
