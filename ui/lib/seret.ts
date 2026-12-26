/**
 * Seret dan lepas dengan pointer. Seret-lepas bawaan HTML berbeda-beda di WebKit dan WebView2,
 * dan bayangannya tidak bisa diberi gaya.
 */
export interface Target<T> {
  accepts: (item: T) => boolean
  drop: (item: T, after: boolean) => void
  /** Item dilepas ke dalamnya, bukan sebelum atau sesudahnya. */
  whole?: boolean
  /** Item berjajar ke samping, jadi sisi kiri atau kanan yang menentukan. */
  beside?: () => boolean
}

export class Drag<T> {
  /** Yang sedang diseret; daftar sebaiknya tidak digambar ulang selama ini terisi. */
  item: T | null = null
  #targets = new WeakMap<Element, Target<T>>()
  #done: () => void

  constructor(done: () => void) {
    this.#done = done
  }

  target(el: HTMLElement, t: Target<T>): void {
    this.#targets.set(el, t)
    el.dataset['lepas'] = ''
  }

  source(el: HTMLElement, what: () => T): void {
    el.addEventListener('pointerdown', (down) => {
      if (down.button !== 0 || (down.target as Element).closest('.ikon, a[href] ~ button')) return
      let ghost: HTMLElement | null = null
      let over: HTMLElement | null = null
      let after = false
      const box = el.getBoundingClientRect()
      const clear = (): void => { over?.classList.remove('sebelum', 'sesudah', 'ke-dalam'); over = null }

      const move = (e: PointerEvent): void => {
        if (!ghost) {
          if (Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < 6) return
          this.item = what()
          ghost = el.cloneNode(true) as HTMLElement
          ghost.classList.add('bayangan')
          ghost.style.width = box.width + 'px'
          document.body.append(ghost)
          el.classList.add('seret')
          document.documentElement.classList.add('menyeret')
        }
        ghost.style.transform = `translate(${box.x + (e.clientX - down.clientX) * .25}px, ${box.y + e.clientY - down.clientY}px)`
        clear()
        const at = document.elementFromPoint(e.clientX, e.clientY)
        for (let x = at?.closest<HTMLElement>('[data-lepas]'); x; x = x.parentElement?.closest<HTMLElement>('[data-lepas]')) {
          const t = this.#targets.get(x)
          if (!t || x === el || !t.accepts(this.item!)) continue
          const r = x.getBoundingClientRect()
          after = t.beside?.() ? e.clientX > r.x + r.width / 2 : e.clientY > r.y + r.height / 2
          x.classList.add(t.whole ? 'ke-dalam' : after ? 'sesudah' : 'sebelum')
          over = x
          break
        }
      }
      const end = (e: PointerEvent): void => {
        removeEventListener('pointermove', move)
        removeEventListener('pointerup', end)
        removeEventListener('pointercancel', end)
        if (!ghost) return
        const item = this.item!
        const t = e.type === 'pointerup' && over ? this.#targets.get(over) : undefined
        clear()
        ghost.remove()
        el.classList.remove('seret')
        document.documentElement.classList.remove('menyeret')
        this.item = null
        // Klik yang menyusul setelah menyeret bukan klik.
        addEventListener('click', stop, { capture: true, once: true })
        setTimeout(() => removeEventListener('click', stop, true))
        t?.drop(item, after)
        this.#done()
      }
      addEventListener('pointermove', move)
      addEventListener('pointerup', end)
      addEventListener('pointercancel', end)
    })
    el.addEventListener('dragstart', (e) => e.preventDefault())
  }
}

function stop(e: Event): void {
  e.preventDefault()
  e.stopPropagation()
}
