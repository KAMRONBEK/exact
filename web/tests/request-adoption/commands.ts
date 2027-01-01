export function shareFiles(paths: string[]) {
  return paths.map(path => new File(["Lamp 7"], path.slice("app:/data/".length), { type: "text/plain" }))
}

export function saveFile(path: string, name: string) {
  Object.assign(window, { saved: [path, name] })
}
