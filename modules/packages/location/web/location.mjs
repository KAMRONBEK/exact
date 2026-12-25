const ANSWERS = {1: "denied", 2: "unavailable", 3: "timeout"};

export function implementation({root}) {
  const nav = () => root.ownerDocument.defaultView.navigator;
  return {
    getCurrentPosition(_args, signal) {
      const {geolocation} = nav();
      if (!geolocation) return Promise.resolve({status: "unavailable", coords: null});
      return new Promise((resolve, reject) => {
        const cancel = () => reject(Error("Cancelled"));
        if (signal?.aborted) return cancel();
        signal?.addEventListener("abort", cancel, {once: true});
        const finish = (status, coords = null) => {
          signal?.removeEventListener("abort", cancel);
          resolve({status, coords});
        };
        geolocation.getCurrentPosition(
          ({coords: {latitude, longitude, accuracy}}) => finish("located", {latitude, longitude, accuracy}),
          ({code}) => finish(ANSWERS[code] ?? "unavailable"),
          {timeout: 15_000, maximumAge: 60_000},
        );
      });
    },
    async geolocationPermission() {
      try {
        return {state: (await nav().permissions.query({name: "geolocation"})).state};
      } catch {
        // A browser without the Permissions API answers only by asking.
        return {state: "prompt"};
      }
    },
  };
}
