import ExactApp

#if canImport(Darwin)
  import Darwin
  private let kSockStream: Int32 = SOCK_STREAM
  private let kSockDgram: Int32 = SOCK_DGRAM
  private let posixSocket = Darwin.socket
  private let posixBind = Darwin.bind
  private let posixListen = Darwin.listen
  private let posixAccept = Darwin.accept
  private let posixConnect = Darwin.connect
  private let posixGetsockname = Darwin.getsockname
  private let posixRead = Darwin.read
  private let posixWrite = Darwin.write
  private let posixSendto = Darwin.sendto
  private let posixRecvfrom = Darwin.recvfrom
  private let posixClose = Darwin.close
#elseif canImport(Android)
  import Android
  private let kSockStream: Int32 = Int32(SOCK_STREAM)
  private let kSockDgram: Int32 = Int32(SOCK_DGRAM)
  private let posixSocket = Android.socket
  private let posixBind = Android.bind
  private let posixListen = Android.listen
  private let posixAccept = Android.accept
  private let posixConnect = Android.connect
  private let posixGetsockname = Android.getsockname
  private let posixRead = Android.read
  private let posixWrite = Android.write
  private let posixSendto = Android.sendto
  private let posixRecvfrom = Android.recvfrom
  private let posixClose = Android.close
#elseif canImport(Glibc)
  import Glibc
  private let kSockStream: Int32 = Int32(SOCK_STREAM.rawValue)
  private let kSockDgram: Int32 = Int32(SOCK_DGRAM.rawValue)
  private let posixSocket = Glibc.socket
  private let posixBind = Glibc.bind
  private let posixListen = Glibc.listen
  private let posixAccept = Glibc.accept
  private let posixConnect = Glibc.connect
  private let posixGetsockname = Glibc.getsockname
  private let posixRead = Glibc.read
  private let posixWrite = Glibc.write
  private let posixSendto = Glibc.sendto
  private let posixRecvfrom = Glibc.recvfrom
  private let posixClose = Glibc.close
#elseif os(Windows)
  import WinSDK
#endif

final class NetApp {
  func netOp(_ op: String) async throws -> String {
    switch op {
    case "tcp":
      return try await runTcp()
    case "udp":
      return try await runUdp()
    case "life":
      switch Life.state() {
      case .foreground: return "foreground"
      case .background: return "background"
      }
    default:
      throw ExactError.code("E_BAD_OP", op)
    }
  }
}

#if os(Windows)

  private final class WinTcpServerArgs: @unchecked Sendable {
    let listenSock: SOCKET
    var reply: String = ""
    init(_ s: SOCKET) { self.listenSock = s }
  }

  private let winTcpServerEntry: @convention(c) (LPVOID?) -> DWORD = { raw in
    guard let raw else { return 0 }
    let args = Unmanaged<WinTcpServerArgs>.fromOpaque(raw).takeUnretainedValue()
    defer { _ = closesocket(args.listenSock) }
    var peer = sockaddr()
    var peerLen = Int32(MemoryLayout<sockaddr>.size)
    let cfd = accept(args.listenSock, &peer, &peerLen)
    guard cfd != INVALID_SOCKET else { return 0 }
    defer { _ = closesocket(cfd) }
    var buf = [CChar](repeating: 0, count: 64)
    let n = recv(cfd, &buf, Int32(buf.count), 0)
    if n > 0 {
      let bytes = buf[0..<Int(n)].map { UInt8(bitPattern: $0) }
      let replyBytes = Array("echo:".utf8) + bytes
      _ = replyBytes.withUnsafeBytes { rawBuf in
        send(cfd, rawBuf.bindMemory(to: CChar.self).baseAddress, Int32(replyBytes.count), 0)
      }
      args.reply = String(decoding: replyBytes, as: UTF8.self)
    }
    return 0
  }

  private func runTcp() async throws -> String {
    try await blocking {
      var wsa = WSADATA()
      _ = WSAStartup(WORD(0x0202), &wsa)
      let lfd = socket(AF_INET, SOCK_STREAM, 0)
      guard lfd != INVALID_SOCKET else { throw ExactError.code("E_TCP", "socket failed") }
      var addr = sockaddr_in()
      addr.sin_family = ADDRESS_FAMILY(AF_INET)
      addr.sin_port = 0
      addr.sin_addr.S_un.S_addr = UInt32(0x0100_007f)
      let bound = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          bind(lfd, $0, Int32(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard bound == 0, listen(lfd, 4) == 0 else {
        _ = closesocket(lfd)
        throw ExactError.code("E_TCP", "bind/listen failed")
      }
      var boundAddr = sockaddr_in()
      var boundLen = Int32(MemoryLayout<sockaddr_in>.size)
      let gotName = withUnsafeMutablePointer(to: &boundAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          getsockname(lfd, $0, &boundLen)
        }
      }
      guard gotName == 0 else {
        _ = closesocket(lfd)
        throw ExactError.code("E_TCP", "getsockname failed")
      }
      let args = WinTcpServerArgs(lfd)
      let thread = CreateThread(
        nil, 0, winTcpServerEntry, Unmanaged.passUnretained(args).toOpaque(), 0, nil)
      let cfd = socket(AF_INET, SOCK_STREAM, 0)
      guard cfd != INVALID_SOCKET else {
        if let thread {
          _ = WaitForSingleObject(thread, INFINITE)
          _ = CloseHandle(thread)
        }
        throw ExactError.code("E_TCP", "client socket failed")
      }
      defer { _ = closesocket(cfd) }
      let connected = withUnsafePointer(to: &boundAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          connect(cfd, $0, Int32(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard connected == 0 else { throw ExactError.code("E_TCP", "connect failed") }
      let msg = Array("hello-tcp".utf8)
      _ = msg.withUnsafeBytes { rawBuf in
        send(cfd, rawBuf.bindMemory(to: CChar.self).baseAddress, Int32(msg.count), 0)
      }
      var buf = [CChar](repeating: 0, count: 64)
      let rn = recv(cfd, &buf, Int32(buf.count), 0)
      if let thread {
        _ = WaitForSingleObject(thread, INFINITE)
        _ = CloseHandle(thread)
      }
      guard rn > 0 else { throw ExactError.code("E_TCP", "client read failed") }
      let clientReply = String(
        decoding: buf[0..<Int(rn)].map { UInt8(bitPattern: $0) }, as: UTF8.self)
      guard args.reply == clientReply else {
        throw ExactError.code("E_TCP", "server/client mismatch")
      }
      return clientReply
    }
  }

  private func runUdp() async throws -> String {
    try await blocking {
      var wsa = WSADATA()
      _ = WSAStartup(WORD(0x0202), &wsa)
      let srv = socket(AF_INET, SOCK_DGRAM, 0)
      let cli = socket(AF_INET, SOCK_DGRAM, 0)
      guard srv != INVALID_SOCKET, cli != INVALID_SOCKET else {
        if srv != INVALID_SOCKET { _ = closesocket(srv) }
        if cli != INVALID_SOCKET { _ = closesocket(cli) }
        throw ExactError.code("E_UDP", "socket failed")
      }
      defer {
        _ = closesocket(srv)
        _ = closesocket(cli)
      }
      var srvAddr = sockaddr_in()
      srvAddr.sin_family = ADDRESS_FAMILY(AF_INET)
      srvAddr.sin_port = 0
      srvAddr.sin_addr.S_un.S_addr = UInt32(0x0100_007f)
      let srvBound = withUnsafePointer(to: &srvAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          bind(srv, $0, Int32(MemoryLayout<sockaddr_in>.size))
        }
      }
      var srvLen = Int32(MemoryLayout<sockaddr_in>.size)
      let gotSrv = withUnsafeMutablePointer(to: &srvAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          getsockname(srv, $0, &srvLen)
        }
      }
      guard srvBound == 0, gotSrv == 0 else { throw ExactError.code("E_UDP", "server bind failed") }
      var cliAddr = sockaddr_in()
      cliAddr.sin_family = ADDRESS_FAMILY(AF_INET)
      cliAddr.sin_port = 0
      cliAddr.sin_addr.S_un.S_addr = UInt32(0x0100_007f)
      let cliBound = withUnsafePointer(to: &cliAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          bind(cli, $0, Int32(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard cliBound == 0 else { throw ExactError.code("E_UDP", "client bind failed") }
      let payload = Array("hello-udp".utf8)
      let sent = payload.withUnsafeBytes { rawBuf in
        withUnsafePointer(to: &srvAddr) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            sendto(
              cli, rawBuf.bindMemory(to: CChar.self).baseAddress, Int32(payload.count), 0, $0,
              Int32(MemoryLayout<sockaddr_in>.size))
          }
        }
      }
      guard Int(sent) == payload.count else { throw ExactError.code("E_UDP", "sendto failed") }
      var buf = [CChar](repeating: 0, count: 64)
      var peer = sockaddr()
      var peerLen = Int32(MemoryLayout<sockaddr>.size)
      let n = recvfrom(srv, &buf, Int32(buf.count), 0, &peer, &peerLen)
      guard n > 0 else { throw ExactError.code("E_UDP", "server recvfrom failed") }
      let out = Array("udp:".utf8) + buf[0..<Int(n)].map { UInt8(bitPattern: $0) }
      let sentBack = out.withUnsafeBytes { rawBuf in
        sendto(
          srv, rawBuf.bindMemory(to: CChar.self).baseAddress, Int32(out.count), 0, &peer, peerLen)
      }
      guard Int(sentBack) == out.count else {
        throw ExactError.code("E_UDP", "reply sendto failed")
      }
      let rn = recvfrom(cli, &buf, Int32(buf.count), 0, nil, nil)
      guard rn > 0 else { throw ExactError.code("E_UDP", "client recvfrom failed") }
      return String(decoding: buf[0..<Int(rn)].map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }
  }

#else

  private final class PosixTcpServerArgs: @unchecked Sendable {
    let lfd: Int32
    var reply: String = ""
    init(_ fd: Int32) { self.lfd = fd }
  }

  private func runPosixTcpServer(_ args: PosixTcpServerArgs) {
    defer { _ = posixClose(args.lfd) }
    var peer = sockaddr()
    var peerLen = socklen_t(MemoryLayout<sockaddr>.size)
    let cfd = posixAccept(args.lfd, &peer, &peerLen)
    guard cfd >= 0 else { return }
    defer { _ = posixClose(cfd) }
    var buf = [UInt8](repeating: 0, count: 64)
    let n = posixRead(cfd, &buf, buf.count)
    if n > 0 {
      let reply = Array("echo:".utf8) + buf[0..<n]
      _ = reply.withUnsafeBytes { posixWrite(cfd, $0.baseAddress!, $0.count) }
      args.reply = String(decoding: reply, as: UTF8.self)
    }
  }

  #if canImport(Darwin)
    private let posixTcpEntry:
      @convention(c) (UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? = { raw in
        runPosixTcpServer(Unmanaged<PosixTcpServerArgs>.fromOpaque(raw).takeUnretainedValue())
        return nil
      }
  #else
    private let posixTcpEntry:
      @convention(c) (UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? = { raw in
        if let raw {
          runPosixTcpServer(Unmanaged<PosixTcpServerArgs>.fromOpaque(raw).takeUnretainedValue())
        }
        return nil
      }
  #endif

  private func loopbackAddr() -> sockaddr_in {
    var addr = sockaddr_in()
    #if canImport(Darwin)
      addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    #endif
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = 0
    addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
    return addr
  }

  private func runTcp() async throws -> String {
    try await blocking {
      let lfd = posixSocket(AF_INET, kSockStream, 0)
      guard lfd >= 0 else { throw ExactError.code("E_TCP", "socket failed") }
      var yes: Int32 = 1
      setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
      var addr = loopbackAddr()
      let bound = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixBind(lfd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard bound == 0, posixListen(lfd, 4) == 0 else {
        _ = posixClose(lfd)
        throw ExactError.code("E_TCP", "bind/listen failed")
      }
      var boundAddr = sockaddr_in()
      var boundLen = socklen_t(MemoryLayout<sockaddr_in>.size)
      let gotName = withUnsafeMutablePointer(to: &boundAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixGetsockname(lfd, $0, &boundLen)
        }
      }
      guard gotName == 0 else {
        _ = posixClose(lfd)
        throw ExactError.code("E_TCP", "getsockname failed")
      }

      let args = PosixTcpServerArgs(lfd)
      #if canImport(Darwin)
        var tid: pthread_t?
      #else
        var tid = pthread_t()
      #endif
      let rc = pthread_create(
        &tid, nil, posixTcpEntry, Unmanaged.passUnretained(args).toOpaque())
      guard rc == 0 else {
        _ = posixClose(lfd)
        throw ExactError.code("E_TCP", "pthread_create failed")
      }

      let cfd = posixSocket(AF_INET, kSockStream, 0)
      guard cfd >= 0 else {
        #if canImport(Darwin)
          if let tid { pthread_join(tid, nil) }
        #else
          pthread_join(tid, nil)
        #endif
        throw ExactError.code("E_TCP", "client socket failed")
      }
      defer { _ = posixClose(cfd) }
      let connected = withUnsafePointer(to: &boundAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixConnect(cfd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard connected == 0 else {
        #if canImport(Darwin)
          if let tid { pthread_join(tid, nil) }
        #else
          pthread_join(tid, nil)
        #endif
        throw ExactError.code("E_TCP", "connect failed")
      }
      let msg = Array("hello-tcp".utf8)
      _ = msg.withUnsafeBytes { posixWrite(cfd, $0.baseAddress!, $0.count) }
      var buf = [UInt8](repeating: 0, count: 64)
      let rn = posixRead(cfd, &buf, buf.count)
      #if canImport(Darwin)
        if let tid { pthread_join(tid, nil) }
      #else
        pthread_join(tid, nil)
      #endif
      guard rn > 0 else { throw ExactError.code("E_TCP", "client read failed") }
      let clientReply = String(decoding: buf[0..<rn], as: UTF8.self)
      guard args.reply == clientReply else {
        throw ExactError.code("E_TCP", "server/client mismatch")
      }
      return clientReply
    }
  }

  private func runUdp() async throws -> String {
    try await blocking {
      let srv = posixSocket(AF_INET, kSockDgram, 0)
      let cli = posixSocket(AF_INET, kSockDgram, 0)
      guard srv >= 0, cli >= 0 else {
        if srv >= 0 { _ = posixClose(srv) }
        if cli >= 0 { _ = posixClose(cli) }
        throw ExactError.code("E_UDP", "socket failed")
      }
      defer {
        _ = posixClose(srv)
        _ = posixClose(cli)
      }

      var srvAddr = loopbackAddr()
      let srvBound = withUnsafePointer(to: &srvAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixBind(srv, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
      }
      var srvLen = socklen_t(MemoryLayout<sockaddr_in>.size)
      let gotSrv = withUnsafeMutablePointer(to: &srvAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixGetsockname(srv, $0, &srvLen)
        }
      }
      guard srvBound == 0, gotSrv == 0 else {
        throw ExactError.code("E_UDP", "server bind failed")
      }

      var cliAddr = loopbackAddr()
      let cliBound = withUnsafePointer(to: &cliAddr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
          posixBind(cli, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
      }
      guard cliBound == 0 else {
        throw ExactError.code("E_UDP", "client bind failed")
      }

      let payload = Array("hello-udp".utf8)
      let sent = payload.withUnsafeBytes { raw in
        withUnsafePointer(to: &srvAddr) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            posixSendto(
              cli, raw.baseAddress!, raw.count, 0, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
          }
        }
      }
      guard sent == payload.count else { throw ExactError.code("E_UDP", "sendto failed") }

      var buf = [UInt8](repeating: 0, count: 64)
      var peer = sockaddr()
      var peerLen = socklen_t(MemoryLayout<sockaddr>.size)
      let n = posixRecvfrom(srv, &buf, buf.count, 0, &peer, &peerLen)
      guard n > 0 else { throw ExactError.code("E_UDP", "server recvfrom failed") }

      let out = Array("udp:".utf8) + buf[0..<n]
      let sentBack = out.withUnsafeBytes { raw in
        posixSendto(srv, raw.baseAddress!, raw.count, 0, &peer, peerLen)
      }
      guard sentBack == out.count else { throw ExactError.code("E_UDP", "reply sendto failed") }

      let rn = posixRecvfrom(cli, &buf, buf.count, 0, nil, nil)
      guard rn > 0 else { throw ExactError.code("E_UDP", "client recvfrom failed") }
      return String(decoding: buf[0..<rn], as: UTF8.self)
    }
  }

#endif

let exactApp = exactExport(NetApp.self, "netOp")
