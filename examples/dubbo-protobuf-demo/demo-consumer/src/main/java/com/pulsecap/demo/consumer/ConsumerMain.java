package com.pulsecap.demo.consumer;

import com.pulsecap.demo.api.GreeterGrpc;
import com.pulsecap.demo.api.HelloReply;
import com.pulsecap.demo.api.HelloRequest;
import io.grpc.netty.shaded.io.grpc.netty.NettyChannelBuilder;

import java.net.InetSocketAddress;

public final class ConsumerMain {
    public static void main(String[] args) {
        var channel = NettyChannelBuilder.forAddress(new InetSocketAddress("127.0.0.1", Integer.getInteger("port", 50051))).usePlaintext().build();
        HelloReply reply = GreeterGrpc.newBlockingStub(channel).sayHello(HelloRequest.newBuilder().setName("PulseCap").build());
        System.out.println(reply.getMessage() + " @ " + reply.getTimestamp());
        channel.shutdownNow();
    }
}
