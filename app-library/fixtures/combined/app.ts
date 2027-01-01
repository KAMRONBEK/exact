import { scale } from "exact:app"

let total = 0

export function nextScore(step: number): number {
  total += scale(step)
  return total
}
