# One direct chat for a human testing the app protocol. See docs/app-guide.md.
require "etc"
require "json"
require "securerandom"
require "socket"

listen = ARGV.first == "--listen"
ARGV.shift if listen
valid_args = listen ? ARGV.length == 1 : (1..2).cover?(ARGV.length)
abort "Usage: agent.rb CHAT [TEXT] or agent.rb --listen CHAT" unless valid_args
chat, text = ARGV
path = "/Library/Application Support/sig-comm/run/sig-comm.sock"
uid = Etc.getpwnam("_sigcomm").uid
file = File.lstat(path)
abort "Unexpected socket or owner" unless file.socket? && file.uid == uid

def request(socket, id, method, params)
  socket.puts JSON.generate({jsonrpc: "2.0", id: id, method: method, params: params})
end

def receive(socket)
  line = socket.gets(1_048_577)
  abort "Connection closed or incomplete response" unless line&.end_with?("\n")
  packet = JSON.parse(line)
  abort packet.dig("error", "data", "reason").to_s.dump if packet.key?("error")
  packet
end

UNIXSocket.open(path) do |socket|
  abort "Unexpected service account" unless socket.getpeereid.first == uid
  request(socket, 1, "hello", {app: "agent", version: 1, chat: chat})
  hello = receive(socket).fetch("result")
  puts "Connection: #{hello.dig('health', 'connection')}"

  if text
    request(socket, 2, "send", {scope_id: hello.fetch("scope_id"),
                                client_id: SecureRandom.uuid, chat: chat, text: text})
    # Leave notifications unacknowledged for the next inbox run.
    loop do
      packet = receive(socket)
      next unless packet["id"] == 2
      puts "queued #{packet.fetch('result').fetch('send_id')}"
      break
    end
  else
    id = 1
    pending = {}
    replayed = false
    until !listen && replayed && pending.empty?
      packet = receive(socket)
      if packet.key?("id")
        pending.delete(packet["id"])
        next
      end
      next if replayed && !listen
      case packet.fetch("method")
      when "message", "delivery"
        event = packet.fetch("params")
        if packet["method"] == "message"
          puts "#{chat}: #{event.fetch('text').dump}"
        else
          puts "#{event.fetch('outcome')} #{event.fetch('send_id')} #{event['reason']}".rstrip
        end
        STDOUT.flush
        id += 1
        pending[id] = true
        request(socket, id, "ack", {event_id: event.fetch("event_id")})
      when "replay_end"
        replayed = true
        puts "Listening for #{chat}. Press Ctrl-C to stop." if listen
      end
    end
    puts "Inbox complete."
  end
end
