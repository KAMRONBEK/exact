final class RegistrationModule: ExactModule {
    override func later(_ request: [String: Any], reply: ExactReply) {
        reply.send(["echo": request])
    }
}

let exactModule: ExactModule.Type = RegistrationModule.self
