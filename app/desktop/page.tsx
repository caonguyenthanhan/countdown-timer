"use client";

import { useState, useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from "@/components/ui/card";
import { Clock, Plus, RefreshCw, Power, AlertTriangle } from 'lucide-react';
import Image from "next/image";
import { 
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

// Khai báo kiểu cho window.electronAPI
declare global {
  interface Window {
    electronAPI?: {
      shutdownComputer: (seconds: number) => Promise<boolean>;
      cancelShutdown: () => Promise<boolean>;
    }
  }
}

export default function DesktopCountdownTimer() {
  const [remainingTime, setRemainingTime] = useState<number | null>(null);
  const [shutdownTime, setShutdownTime] = useState<Date | null>(null);
  const [currentTime, setCurrentTime] = useState<string>("");
  const [showConfirmDialog, setShowConfirmDialog] = useState(false);
  const [selectedTime, setSelectedTime] = useState(0);
  const timerRef = useRef<NodeJS.Timeout | null>(null);
  const [showSelection, setShowSelection] = useState(true);
  const [isShutdownScheduled, setIsShutdownScheduled] = useState(false);

  // Update current time every second
  useEffect(() => {
    const interval = setInterval(() => {
      const now = new Date();
      setCurrentTime(now.toLocaleTimeString());
    }, 1000);
    
    return () => clearInterval(interval);
  }, []);

  // Handle countdown timer
  useEffect(() => {
    if (remainingTime === null) return;
    
    if (remainingTime > 0) {
      timerRef.current = setTimeout(() => {
        setRemainingTime(prev => prev !== null ? prev - 1 : null);
      }, 1000);
    } else if (remainingTime === 0) {
      // Trigger shutdown
      if (window.electronAPI) {
        window.electronAPI.shutdownComputer(1);
      } else {
        console.log("Shutdown would occur now in a desktop application");
      }
      setIsShutdownScheduled(true);
    }
    
    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
    };
  }, [remainingTime]);

  const confirmShutdown = (minutes: number) => {
    setSelectedTime(minutes);
    setShowConfirmDialog(true);
  };

  const startCountdown = () => {
    const seconds = selectedTime * 60;
    setRemainingTime(seconds);
    
    const now = new Date();
    const shutdownAt = new Date(now.getTime() + seconds * 1000);
    setShutdownTime(shutdownAt);
    
    setShowSelection(false);
    setShowConfirmDialog(false);
  };

  const addTime = (minutes: number) => {
    if (remainingTime === null) return;
    
    const additionalSeconds = minutes * 60;
    setRemainingTime(prev => prev !== null ? prev + additionalSeconds : null);
    
    if (shutdownTime) {
      const newShutdownTime = new Date(shutdownTime.getTime() + additionalSeconds * 1000);
      setShutdownTime(newShutdownTime);
    }
  };

  const restart = () => {
    if (timerRef.current) clearTimeout(timerRef.current);
    
    // Cancel shutdown
    if (window.electronAPI) {
      window.electronAPI.cancelShutdown();
    }
    
    setRemainingTime(null);
    setShutdownTime(null);
    setShowSelection(true);
    setIsShutdownScheduled(false);
  };

  const formatTime = (totalSeconds: number) => {
    const minutes = Math.floor(totalSeconds / 60);
    const seconds = totalSeconds % 60;
    return `${minutes.toString().padStart(2, '0')}:${seconds.toString().padStart(2, '0')}`;
  };

  return (
    <div className="min-h-screen flex items-center justify-center bg-black p-4">
      <div className="absolute inset-0 overflow-hidden z-0">
        <div className="relative w-full h-full">
          <Image 
            src="https://hebbkx1anhila5yf.public.blob.vercel-storage.com/background-hGNYoroE8CnMoI2eJwps8W5rPjlbES.gif" 
            alt="Background animation" 
            fill 
            className="object-cover opacity-50"
          />
        </div>
      </div>
      
      {isShutdownScheduled ? (
        <Card className="w-full max-w-md z-10 bg-black/80 border-gray-800 text-white">
          <CardHeader className="text-center border-b border-gray-800">
            <CardTitle className="text-2xl font-bold text-red-500">
              Đang tắt máy
            </CardTitle>
          </CardHeader>
          <CardContent className="pt-6 flex flex-col items-center">
            <AlertTriangle className="h-20 w-20 text-red-500 mb-4" />
            <p className="text-center text-xl">
              Máy tính sẽ tắt trong vài giây nữa.
            </p>
          </CardContent>
        </Card>
      ) : (
        <Card className="w-full max-w-md z-10 bg-black/80 border-gray-800 text-white">
          <CardHeader className="text-center border-b border-gray-800">
            <CardTitle className="text-2xl font-bold">
              {showSelection ? "Chọn thời gian đếm ngược tắt máy" : "Đồng hồ đếm ngược tắt máy"}
            </CardTitle>
          </CardHeader>
          
          <CardContent className="pt-6">
            {showSelection ? (
              <div className="grid grid-cols-2 gap-4">
                {[
                  { label: "10 phút", value: 10 },
                  { label: "15 phút", value: 15 },
                  { label: "30 phút", value: 30 },
                  { label: "1 tiếng", value: 60 },
                  { label: "1 tiếng rưỡi", value: 90 },
                  { label: "2 tiếng", value: 120 }
                ].map((option) => (
                  <Button 
                    key={option.value}
                    variant="outline" 
                    className="h-16 text-lg border-gray-700 hover:bg-gray-800"
                    onClick={() => confirmShutdown(option.value)}
                  >
                    {option.label}
                  </Button>
                ))}
              </div>
            ) : (
              <div className="flex flex-col items-center space-y-6">
                <div className="text-7xl font-mono font-bold">
                  {remainingTime !== null ? formatTime(remainingTime) : "00:00"}
                </div>
                
                <div className="grid grid-cols-4 gap-2 w-full">
                  {[5, 10, 15, 30].map((minutes) => (
                    <Button 
                      key={minutes}
                      variant="outline" 
                      className="border-gray-700 hover:bg-gray-800"
                      onClick={() => addTime(minutes)}
                    >
                      <Plus className="mr-1 h-4 w-4" />
                      {minutes}m
                    </Button>
                  ))}
                </div>
                
                {shutdownTime && (
                  <div className="text-center text-gray-300">
                    <p>Thời gian tắt dự đoán:</p>
                    <p className="text-xl">{shutdownTime.toLocaleTimeString()}</p>
                  </div>
                )}
              </div>
            )}
          </CardContent>
          
          <CardFooter className="flex flex-col space-y-4 border-t border-gray-800 pt-4">
            <div className="flex items-center justify-center w-full text-gray-300">
              <Clock className="mr-2 h-4 w-4" />
              <span>Thời gian hiện tại: {currentTime}</span>
            </div>
            
            {!showSelection && (
              <Button 
                variant="ghost" 
                className="w-full hover:bg-gray-800"
                onClick={restart}
              >
                <RefreshCw className="mr-2 h-4 w-4" />
                Bắt đầu lại
              </Button>
            )}
          </CardFooter>
        </Card>
      )}
      
      <Dialog open={showConfirmDialog} onOpenChange={setShowConfirmDialog}>
        <DialogContent className="bg-gray-900 text-white border-gray-800">
          <DialogHeader>
            <DialogTitle>Xác nhận tắt máy</DialogTitle>
            <DialogDescription className="text-gray-400">
              Máy tính sẽ tự động tắt sau {selectedTime} phút. Bạn có chắc chắn muốn tiếp tục?
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setShowConfirmDialog(false)}>
              Hủy
            </Button>
            <Button onClick={startCountdown}>
              <Power className="mr-2 h-4 w-4" />
              Xác nhận
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}