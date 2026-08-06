package com.pulsecap.demo.provider;

import com.pulsecap.demo.api.GreeterGrpc;
import com.pulsecap.demo.api.HelloReply;
import io.grpc.Server;
import io.grpc.ServerBuilder;
import io.grpc.stub.StreamObserver;
import org.apache.dubbo.config.annotation.DubboService;

import java.time.Instant;

/** Triple/Protobuf 兼容 Provider，可被 PulseCap 作为 gRPC/Triple 接口调用。 */
public final class ProviderMain {
    public static void main(String[] args) throws Exception {
        Server server = ServerBuilder.forPort(Integer.getInteger("port", 50051))
            .addService(new GreeterImpl()).build().start();
        System.out.println("PulseCap protobuf provider listening on " + server.getPort());
        server.awaitTermination();
    }

    @DubboService(protocol = "tri")
    private static final class GreeterImpl extends GreeterGrpc.GreeterImplBase {
        @Override public void sayHello(com.pulsecap.demo.api.HelloRequest request, StreamObserver<HelloReply> observer) {
            observer.onNext(HelloReply.newBuilder().setMessage("Hello, " + request.getName()).setTimestamp(Instant.now().toEpochMilli()).build());
            observer.onCompleted();
        }
    }
}
